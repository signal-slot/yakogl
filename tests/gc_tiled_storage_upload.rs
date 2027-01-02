// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a texture whose storage the back end
//! owns is one TILED resource, written where its layout says and sampled
//! from there (issue #24, docs/notes/gc-tiled-storage.md section 5 row 2).
//!
//! On the GC7000 (`vivante::owned`) the GL core lays a cube, a 2D
//! array, a 3D texture and any texture of 8-byte or 16-byte texels out as
//! `vivante::owned::owned_layout` says (Mesa's `setup_miptree`: 16x4
//! padding, levels on 64 bytes, a 3D level's slices halving, the two planes
//! of a 128-bit level) and hands every glTexImage*, glTexSubImage* and
//! glTexStorage* texel to the `write_texels` hook. For one texture of each
//! class this file checks that
//!
//! - the whole storage is the texels 4x4-tiled at the layout's offsets and
//!   zero everywhere else, after the uploads and again after a sub-image;
//! - `read_texels` gives every level and layer back, row for row;
//! - the bytes a rectangle changes (a window's depth too) are inside the
//!   range its cache flush covers;
//! - a draw that samples it programs Mesa's descriptor for a TILED resource
//!   (ADDRESSING TILED, HALIGN SIXTEEN, LINEAR_STRIDE and SLICE level 0's,
//!   every level's address in the storage; the companion of a 128-bit
//!   texture at each level's second plane), and no other allocation holds
//!   the texels: no tiled copy was made.
//!
//! There is no switch: the hook owns these textures whenever the GC7000's
//! table is installed, and nothing on a stand-in back-end table
//! (tests/gl_owned_layout_default.rs).
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_upload
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    owned_layout, read_texels, GlesTextureBind, TexelAspect, TexelRect, GLES_TEXFMT_ETC2_RGB, GLES_TEXFMT_L8,
    GLES_TEXFMT_R32F, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D,
    GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE,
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
    levels: u8,
    sampler: &'static str,
    coord: &'static str,
}

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, self.bpp, self.w, self.h, self.layers, self.levels, owned::PAD_X)
            .expect("a layout")
    }
}

const CUBE: Tex = Tex {
    id: 1,
    target: GL_TEXTURE_CUBE_MAP,
    kind: Kind::Cube,
    type_: GLES_TEXTYPE_CUBE,
    internal: GL_RGBA8,
    format: GL_RGBA,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RGBA8,
    bpp: 4,
    w: 16,
    h: 16,
    layers: 1,
    levels: 5,
    sampler: "samplerCube",
    coord: "vec3(0.3, 0.5, 0.7)",
};

const ARRAY: Tex = Tex {
    id: 2,
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    type_: GLES_TEXTYPE_2D_ARRAY,
    internal: GL_RGBA16F,
    format: GL_RGBA,
    data_type: GL_HALF_FLOAT,
    texfmt: GLES_TEXFMT_RGBA16F,
    bpp: 8,
    w: 16,
    h: 8,
    layers: 3,
    levels: 5,
    sampler: "sampler2DArray",
    coord: "vec3(0.3, 0.5, 1.0)",
};

const VOLUME: Tex = Tex {
    id: 3,
    target: GL_TEXTURE_3D,
    kind: Kind::Tex3D,
    type_: GLES_TEXTYPE_3D,
    internal: GL_RGBA8,
    format: GL_RGBA,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RGBA8,
    bpp: 4,
    w: 8,
    h: 8,
    layers: 4,
    levels: 4,
    sampler: "sampler3D",
    coord: "vec3(0.3, 0.5, 0.7)",
};

/// One-byte texels (GL_LUMINANCE, stored narrow), every level narrower than
/// the 16-texel padding.
const NARROW: Tex = Tex {
    id: 6,
    target: GL_TEXTURE_CUBE_MAP,
    kind: Kind::Cube,
    type_: GLES_TEXTYPE_CUBE,
    internal: GL_LUMINANCE,
    format: GL_LUMINANCE,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_L8,
    bpp: 1,
    w: 8,
    h: 8,
    layers: 1,
    levels: 4,
    sampler: "samplerCube",
    coord: "vec3(0.3, 0.5, 0.7)",
};

/// 64-bit texels, a size the tiles pad on both axes.
const WIDE64: Tex = Tex {
    id: 4,
    target: GL_TEXTURE_2D,
    kind: Kind::Tex2D,
    type_: GLES_TEXTYPE_2D,
    internal: GL_RGBA16F,
    format: GL_RGBA,
    data_type: GL_HALF_FLOAT,
    texfmt: GLES_TEXFMT_RGBA16F,
    bpp: 8,
    w: 20,
    h: 10,
    layers: 1,
    levels: 1,
    sampler: "sampler2D",
    coord: "vec2(0.3, 0.5)",
};

/// 128-bit texels: two G32R32 planes a level.
const WIDE128: Tex = Tex {
    id: 5,
    target: GL_TEXTURE_2D,
    kind: Kind::Tex2D,
    type_: GLES_TEXTYPE_2D,
    internal: GL_RGBA32F,
    format: GL_RGBA,
    data_type: GL_FLOAT,
    texfmt: GLES_TEXFMT_RGBA32F,
    bpp: 16,
    w: 8,
    h: 8,
    layers: 1,
    levels: 4,
    sampler: "sampler2D",
    coord: "vec2(0.3, 0.5)",
};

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

/// Upload level `l`, layer `layer` (a cube's face) of `t`, or every layer of
/// a level of an array or a volume, into storage that exists.
fn sub_image(t: &Tex, salt: u32, l: u32, layer: u32, rect: (u32, u32, u32, u32)) {
    let (x, y, w, h) = rect;
    let (xi, yi, wi, hi, li) = (x as GLint, y as GLint, w as GLsizei, h as GLsizei, l as GLint);
    let img = image(t, salt, l, layer, rect);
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

/// Make `t` on unit 0 and upload every level and layer with salt 0: a cube
/// and a 2D texture by glTexImage2D, a level at a time; an array by
/// glTexImage3D, a level at a time, all its layers in one call; a volume by
/// glTexStorage3D and a glTexSubImage3D per slice. Returns the storage the
/// uploads allocated: its GPU address and size.
fn upload(t: &Tex) -> (u64, usize) {
    let before = allocations();
    let internal = t.internal as GLint;
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut name: GLuint = 0;
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        if t.kind == Kind::Tex3D {
            glTexStorage3D(
                t.target,
                GLsizei::from(t.levels),
                t.internal,
                t.w as GLsizei,
                t.h as GLsizei,
                t.layers as GLsizei,
            );
            no_error("glTexStorage3D");
        }
        for l in 0..u32::from(t.levels) {
            let (lw, lh) = level_size(t, l);
            let (wi, hi, li) = (lw as GLsizei, lh as GLsizei, l as GLint);
            match t.kind {
                Kind::Tex2D => {
                    let img = image(t, 0, l, 0, (0, 0, lw, lh));
                    glTexImage2D(t.target, li, internal, wi, hi, 0, t.format, t.data_type, img.as_ptr().cast());
                }
                Kind::Cube => {
                    for face in 0..6 {
                        let img = image(t, 0, l, face, (0, 0, lw, lh));
                        let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                        glTexImage2D(target, li, internal, wi, hi, 0, t.format, t.data_type, img.as_ptr().cast());
                    }
                }
                Kind::Array2D => {
                    let img: Vec<u8> = (0..t.layers).flat_map(|k| image(t, 0, l, k, (0, 0, lw, lh))).collect();
                    let d = t.layers as GLsizei;
                    glTexImage3D(t.target, li, internal, wi, hi, d, 0, t.format, t.data_type, img.as_ptr().cast());
                }
                Kind::Tex3D => {
                    for k in 0..level_layers(t, l) {
                        sub_image(t, 0, l, k, (0, 0, lw, lh));
                    }
                }
            }
            no_error(&format!("upload of level {l}"));
        }
        let mip = if t.levels > 1 { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, mip as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(t.target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(t.target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    }
    no_error("texture");
    let bytes = t.layout().bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for the texture: {new:x?}");
    new[0]
}

/// The binding the GL core names `t`'s storage by to the texel hooks.
fn bind_of(t: &Tex, (gpu, size): (u64, usize)) -> GlesTextureBind {
    let cpu = with_platform(|p| p.allocs[&gpu].mem.as_ptr() as *const c_void);
    GlesTextureBind {
        format: t.texfmt,
        type_: t.type_,
        layers: if t.kind == Kind::Cube { 6 } else { t.layers as u16 },
        base_gpu: gpu,
        cpu,
        width: t.w,
        height: t.h,
        bytes: size as u32,
        mip_levels: t.levels,
        owned: 1,
        ..GlesTextureBind::ZERO
    }
}

/// One quad that samples `t` on unit 0: the last kick's writes.
fn draw(t: &Tex) -> Vec<(u32, u32)> {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {} s;\nout vec4 o;\nvoid main() {{ o = texture(s, {}); }}\n",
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

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/// The whole case of one texture: upload, storage, read-back, sub-image,
/// draw.
fn check(t: &Tex) {
    let layout = t.layout();
    let storage = upload(t);
    let (gpu, _) = storage;
    assert_eq!(gpu % u64::from(layout.align), 0, "the storage starts on the layout's alignment");
    assert_eq!(read_gpu(gpu, layout.bytes as usize), expected(t, |_, _, _, _| 0), "the storage after the uploads");

    /* a sub-image of the last layer of level 0, and of level 1 where there
     * is one, cut by tiles on every side */
    let mut subs = vec![(0u32, level_layers(t, 0) - 1, (1u32, 2u32, t.w - 3, t.h - 3))];
    if t.levels > 1 {
        let (w1, h1) = level_size(t, 1);
        subs.push((1, 0, (w1 - 3, 1, 3, h1 - 2)));
    }
    for (l, layer, rect) in &subs {
        sub_image(t, 1, *l, *layer, *rect);
    }
    let salt_of = |l: u32, layer: u32, x: u32, y: u32| {
        let inside = |&(sl, slayer, (rx, ry, rw, rh)): &(u32, u32, (u32, u32, u32, u32))| {
            sl == l && slayer == layer && x >= rx && x < rx + rw && y >= ry && y < ry + rh
        };
        u32::from(subs.iter().any(inside))
    };
    let want = expected(t, salt_of);
    assert_eq!(read_gpu(gpu, layout.bytes as usize), want, "the storage after the sub-images");

    /* read_texels: every level and layer, into rows wider than the level */
    let b = bind_of(t, storage);
    for l in 0..u32::from(t.levels) {
        let (lw, lh) = level_size(t, l);
        let pitch = (lw * t.bpp + 24) as usize;
        for layer in 0..level_layers(t, l) {
            let mut got = vec![0xeeu8; pitch * lh as usize];
            let r = TexelRect { level: l as u8, layer, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
            // SAFETY: `got` holds lh rows of `pitch` bytes; `b` names the live storage.
            unsafe { read_texels(&b, &r, got.as_mut_ptr(), pitch as u32) };
            for y in 0..lh {
                let row = &got[y as usize * pitch..][..pitch];
                let texels: Vec<u8> = (0..lw).flat_map(|x| texel(t, salt_of(l, layer, x, y), l, layer, x, y)).collect();
                assert_eq!(&row[..texels.len()], &texels[..], "read_texels: level {l} layer {layer} row {y}");
                assert!(
                    row[texels.len()..].iter().all(|v| *v == 0xee),
                    "level {l} layer {layer} row {y}: past the row"
                );
            }
        }
    }
    /* and a rectangle inside a level */
    let mut got = vec![0u8; (2 * t.bpp * 3) as usize];
    let r = TexelRect { level: 0, layer: 0, x: 3, y: 5, w: 2, h: 3, ..Default::default() };
    // SAFETY: `got` holds 3 rows of 2 texels.
    unsafe { read_texels(&b, &r, got.as_mut_ptr(), 2 * t.bpp) };
    let texels: Vec<u8> =
        (5..8u32).flat_map(|y| (3..5u32).flat_map(move |x| texel(t, salt_of(0, 0, x, y), 0, 0, x, y))).collect();
    assert_eq!(got, texels, "read_texels of a rectangle");

    /* the draw: the descriptor of a TILED resource, in the storage */
    let stream = draw(t);
    let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
    let word = |d: &[u32], reg: u32| d[reg as usize / 4];
    let l0 = &layout.level[0];
    assert_eq!(
        word(&d, GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "ADDRESSING TILED"
    );
    assert_eq!(
        word(&d, GC_TEXDESC_CONFIG1) & texdesc_halign(0x7),
        texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN),
        "HALIGN SIXTEEN"
    );
    assert_eq!(word(&d, GC_TEXDESC_LINEAR_STRIDE), l0.pitch, "LINEAR_STRIDE: level 0's padded row");
    assert_eq!(word(&d, GC_TEXDESC_SLICE), l0.layer_stride, "SLICE: level 0's layer stride");
    assert_eq!(word(&d, GC_TEXDESC_SIZE), texdesc_size_width(t.w) | texdesc_size_height(t.h), "SIZE");
    for l in 0..u32::from(t.levels) {
        assert_eq!(
            u64::from(word(&d, texdesc_lod_addr(l))),
            gpu + u64::from(layout.level[l as usize].off),
            "level {l}'s address: in the storage, at the layout's offset"
        );
    }
    /* a 128-bit texture's companion: the same words, each level's second plane */
    let others: Vec<Vec<u32>> = (1..32).filter_map(|s| descriptor(&stream, s)).collect();
    if t.bpp == 16 {
        assert_eq!(others.len(), 1, "one companion slot");
        for l in 0..u32::from(t.levels) {
            let p1 = layout.second_plane_offset(l as u8).expect("a second plane");
            assert_eq!(
                u64::from(word(&others[0], texdesc_lod_addr(l))),
                gpu + u64::from(layout.level[l as usize].off + p1),
                "the companion's level {l}: the second plane"
            );
        }
        assert_eq!(word(&others[0], GC_TEXDESC_CONFIG0), word(&d, GC_TEXDESC_CONFIG0), "the companion's CONFIG0");
        assert_eq!(word(&others[0], GC_TEXDESC_SLICE), l0.layer_stride, "the companion's SLICE");
    } else {
        assert!(others.is_empty(), "no other sampler slot is programmed");
    }

    /* no tiled copy: the storage is as it was, and no other allocation
     * holds the first tile row of its level 0 (16 texels' worth of one
     * plane, which a copy at either padding starts with) */
    let key = &want[..(4 * layout.plane_bpp()) as usize];
    let no_copy = |pass: u32| {
        assert_eq!(read_gpu(gpu, layout.bytes as usize), want, "the storage after draw {pass}");
        for (a, size) in allocations() {
            if a == gpu {
                continue;
            }
            let mem = read_gpu(a, size);
            assert!(
                !mem.windows(key.len()).any(|w| w == key),
                "draw {pass}: the allocation at 0x{a:x} ({size} bytes) holds the texture's texels: a copy"
            );
        }
    };
    no_copy(0);
    /* and again, the first draw's kick completed */
    let again = descriptor(&draw(t), 0).expect("a descriptor in slot 0");
    assert_eq!(again, d, "the second draw's descriptor");
    no_copy(1);
}

#[test]
fn a_mipmapped_cube_is_uploaded_tiled_and_sampled_from_its_storage() {
    on_gc7000(|| check(&CUBE));
}

#[test]
fn a_mipmapped_rgba16f_array_is_uploaded_tiled_and_sampled_from_its_storage() {
    on_gc7000(|| check(&ARRAY));
}

#[test]
fn a_mipmapped_volume_is_uploaded_tiled_with_its_depth_halving() {
    on_gc7000(|| check(&VOLUME));
}

#[test]
fn a_one_byte_cube_is_uploaded_tiled_below_the_padding() {
    on_gc7000(|| check(&NARROW));
}

#[test]
fn a_64_bit_2d_texture_is_uploaded_tiled_on_a_page() {
    on_gc7000(|| {
        assert_eq!(WIDE64.layout().align, 4096);
        check(&WIDE64);
    });
}

#[test]
fn a_128_bit_2d_texture_is_uploaded_as_two_tiled_planes() {
    on_gc7000(|| check(&WIDE128));
}

/// The `owned_layout` hook while the switch is on: steps A and B (every
/// uncompressed class, R32F included) and no other, the
/// levels asked for, at `vivante::owned`'s offsets.
#[test]
fn the_hook_owns_the_uncompressed_colour_classes_and_nothing_else() {
    on_gc7000(|| {
        for t in [CUBE, ARRAY, VOLUME, NARROW, WIDE64, WIDE128] {
            let layout = t.layout();
            let o =
                owned_layout(t.type_, t.texfmt, t.w, t.h, if t.kind == Kind::Cube { 6 } else { t.layers }, t.levels)
                    .unwrap_or_else(|| panic!("texture {} is owned", t.id));
            assert_eq!((o.bytes, o.align, o.levels), (layout.bytes, layout.align, t.levels), "texture {}", t.id);
            for l in 0..usize::from(t.levels) {
                let lv = &layout.level[l];
                assert_eq!(
                    (o.level[l].off, o.level[l].pitch, o.level[l].layer_stride),
                    (lv.off, lv.pitch, lv.layer_stride),
                    "texture {} level {l}",
                    t.id
                );
            }
        }
        let owns = |type_, texfmt| owned_layout(type_, texfmt, 16, 16, 6, 1).is_some();
        assert!(owns(GLES_TEXTYPE_2D, GLES_TEXFMT_RGBA8), "a plain 2D texture is owned too (step B)");
        assert!(!owns(GLES_TEXTYPE_2D, GLES_TEXFMT_ETC2_RGB), "but not a 2D block format");
        /* GL_R32F colour: the GL core never asks about a depth texture,
         * whose texels share R32F (tests/gc_tiled_storage_r32f.rs) */
        assert!(owns(GLES_TEXTYPE_2D, GLES_TEXFMT_R32F), "a GL_R32F 2D texture is owned");
        assert!(owns(GLES_TEXTYPE_CUBE, GLES_TEXFMT_R32F), "a GL_R32F cube is owned");
        assert!(owns(GLES_TEXTYPE_2D_ARRAY, GLES_TEXFMT_R32F), "and a GL_R32F array");
        assert!(owns(GLES_TEXTYPE_3D, GLES_TEXFMT_R32F), "and a GL_R32F volume");
        assert!(!owns(GLES_TEXTYPE_CUBE, GLES_TEXFMT_ETC2_RGB), "a block format keeps its block grid");
        assert!(owns(GLES_TEXTYPE_CUBE, GLES_TEXFMT_RGBA8), "a one-level cube is owned too");
    });
}

/// The bytes a rectangle's write changes are inside the range the hooks
/// flush and invalidate for it (`owned::touched`), in each plane.
#[test]
fn a_rectangle_s_bytes_are_inside_the_range_its_cache_flush_covers() {
    for t in [CUBE, ARRAY, VOLUME, NARROW, WIDE64, WIDE128] {
        let layout = t.layout();
        for l in 0..t.levels {
            let lv = layout.level[usize::from(l)];
            let layer = lv.layers - 1;
            let rects = [
                (0, 0, lv.width, lv.height),
                (0, lv.height - 1, lv.width, 1),
                (lv.width - 1, 0, 1, lv.height),
                (lv.width / 2, lv.height / 2, 1, 1),
                (lv.width / 3, lv.height / 3, lv.width - lv.width / 3, lv.height - lv.height / 3),
            ];
            for (x, y, w, h) in rects {
                let mut storage = vec![0u8; layout.bytes as usize];
                let src = vec![0xffu8; (w * h * t.bpp) as usize];
                owned::write_rect(&layout, &mut storage, l, layer, x, y, w, h, &src, (w * t.bpp) as usize);
                let (at, n) = owned::touched(&layout, l, x, y, w, h);
                let first = layout.layer_offset(l, layer) + at;
                let planes = [Some(first), layout.second_plane_offset(l).map(|p1| first + p1 as usize)];
                let written = storage.iter().filter(|b| **b != 0).count();
                assert_eq!(written, (w * h * t.bpp) as usize, "texture {} level {l}: every texel written", t.id);
                for (i, _) in storage.iter().enumerate().filter(|(_, b)| **b != 0) {
                    assert!(
                        planes.iter().flatten().any(|p| i >= *p && i < *p + n),
                        "texture {} level {l} rectangle {w}x{h}+{x}+{y}: byte {i} is outside {planes:?} + {n}",
                        t.id
                    );
                }
                assert!(at + n <= lv.layer_stride as usize, "the range stays in the layer");
            }
        }
    }
    assert_eq!(owned::touched(&CUBE.layout(), 0, 3, 3, 0, 4), (0, 0), "an empty rectangle");
}

/// A rectangle one tile row high that crosses a tile edge and ends inside a
/// tile has its partly covered last tile in the range too, at 32, 64 and 128
/// bits a texel.
#[test]
fn a_rectangle_one_tile_row_high_has_its_partly_covered_last_tile_in_the_range() {
    for t in [CUBE, WIDE64, WIDE128] {
        let layout = t.layout();
        let layer = layout.level[0].layers - 1;
        /* x = 0 ends in the second tile; x = 3 starts in the first and ends
         * in the second; one texel row, and a whole tile row of them */
        for (x, w) in [(0, 6), (3, 2)] {
            for (y, h) in [(0, 1), (5, 1), (4, 4)] {
                let mut storage = vec![0u8; layout.bytes as usize];
                let src = vec![0xffu8; (w * h * t.bpp) as usize];
                owned::write_rect(&layout, &mut storage, 0, layer, x, y, w, h, &src, (w * t.bpp) as usize);
                let (at, n) = owned::touched(&layout, 0, x, y, w, h);
                let first = layout.layer_offset(0, layer) + at;
                let planes = [Some(first), layout.second_plane_offset(0).map(|p1| first + p1 as usize)];
                let written: Vec<usize> = (0..storage.len()).filter(|&i| storage[i] != 0).collect();
                assert_eq!(written.len(), (w * h * t.bpp) as usize, "texture {}: every texel written", t.id);
                for i in written {
                    assert!(
                        planes.iter().flatten().any(|p| i >= *p && i < *p + n),
                        "texture {} ({} bytes a texel) rectangle {w}x{h}+{x}+{y}: byte {i} is outside {planes:?} + {n}",
                        t.id,
                        t.bpp
                    );
                }
            }
        }
    }
}

/// The bytes a window's depth write changes are inside the range the hooks
/// flush and invalidate for it (`owned::window_depth_touched`).
#[test]
fn a_window_depth_rectangle_s_bytes_are_inside_the_range_its_cache_flush_covers() {
    let layout = owned::depth_layout(Kind::Tex2D, 64, 48, 1, 1).expect("a depth layout");
    /* a depth of 1.0 and a stencil of 0xff: every byte of a word changes */
    let texel: Vec<u8> = [1.0f32.to_le_bytes(), 0xffu32.to_le_bytes()].concat();
    let rects = [
        ("the last column is 16", (10, 3, 7, 2)),
        ("the last column is 48", (48, 47, 1, 1)),
        ("a single texel", (5, 5, 1, 1)),
        ("several rows", (1, 2, 30, 5)),
        ("the whole window", (0, 0, 64, 48)),
    ];
    for (what, (x, y, w, h)) in rects {
        let mut storage = vec![0u8; layout.bytes as usize];
        let src = texel.repeat((w * h) as usize);
        let pitch = w as usize * texel.len();
        owned::write_window_depth_rect(&layout, &mut storage, x, y, w, h, TexelAspect::Both, &src, pitch);
        let (at, n) = owned::window_depth_touched(&layout, x, y, w, h);
        let written: Vec<usize> = (0..storage.len()).filter(|&i| storage[i] != 0).collect();
        assert_eq!(written.len(), (w * h * 4) as usize, "{what}: every texel written");
        for i in written {
            assert!(i >= at && i < at + n, "{what}, {w}x{h}+{x}+{y}: byte {i} is outside {at} + {n}");
        }
    }
    assert_eq!(owned::window_depth_touched(&layout, 4, 4, 0, 3), (0, 0), "no column");
    assert_eq!(owned::window_depth_touched(&layout, 4, 4, 3, 0), (0, 0), "no row");
}
