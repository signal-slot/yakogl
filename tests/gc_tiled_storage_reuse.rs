// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a texture whose storage the back end
//! owns stays in place across frames (issue #24,
//! docs/notes/gc-tiled-storage.md). The owned model's replacement of the
//! frame-reuse checks of the derived tiled twin.
//!
//! With `vivante::owned::set_enabled(true)` a mipmapped cube, a 2D array, a
//! 3D texture and a 64-bit and a 128-bit texture are each one TILED resource.
//! For each of them this file samples the texture in four frames, with a
//! glTexSubImage between the second and the third, and holds for every
//! frame after the first that
//!
//! - no pool allocation or free of the texture's size happens (the stand-in
//!   OSAL logs every one);
//! - no resolve-engine kick with a tiled destination is recorded;
//! - the descriptor's level 0 address is the owned storage's GPU address at
//!   the layout's offset, as in the first frame;
//! - after the sub-image the storage holds the new texels where the layout
//!   says, in place, and the next frame samples that same storage, again
//!   with no copy.
//!
//! A 2D texture that is rendered into as a colour attachment and then
//! sampled in the vertex stage (glmark2 terrain's maps) holds the same for
//! frames 2 and later: no tiled-destination RS copy, no CPU bytes counted
//! (`carveout_cpu_bytes`), no pool allocation or free of the map's size, and
//! the vertex descriptor's level 0 address is the render target's address.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_reuse
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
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
    /// Every pool allocation (true) and free (false) with its size, in order.
    events: Vec<(bool, usize)>,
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
        p.events.push((true, size));
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    with_platform(|p| {
        if !m.impl_.is_null() {
            match p.allocs.remove(&m.gpu) {
                Some(a) => p.events.push((false, a.size)),
                None => p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu)),
            }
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
    internal: GLenum,
    format: GLenum,
    data_type: GLenum,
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
    internal: GL_RGBA8,
    format: GL_RGBA,
    data_type: GL_UNSIGNED_BYTE,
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
    internal: GL_RGBA16F,
    format: GL_RGBA,
    data_type: GL_HALF_FLOAT,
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
    internal: GL_RGBA8,
    format: GL_RGBA,
    data_type: GL_UNSIGNED_BYTE,
    bpp: 4,
    w: 8,
    h: 8,
    layers: 4,
    levels: 4,
    sampler: "sampler3D",
    coord: "vec3(0.3, 0.5, 0.7)",
};

/// 64-bit texels, a size the tiles pad on both axes.
const WIDE64: Tex = Tex {
    id: 4,
    target: GL_TEXTURE_2D,
    kind: Kind::Tex2D,
    internal: GL_RGBA16F,
    format: GL_RGBA,
    data_type: GL_HALF_FLOAT,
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
    internal: GL_RGBA32F,
    format: GL_RGBA,
    data_type: GL_FLOAT,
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

/// Pool allocations and frees of exactly `bytes` since event `from`.
fn big_events(from: usize, bytes: usize) -> Vec<(bool, usize)> {
    with_platform(|p| p.events[from..].iter().copied().filter(|e| e.1 == bytes).collect())
}

/// Every RS kick with a tiled destination in the kicks from `from` on.
fn tiled_rs_kicks(from: usize) -> usize {
    let kicks = with_platform(|p| p.kicks[from..].to_vec());
    kicks
        .iter()
        .map(|k| {
            let w = writes(k);
            w.iter().filter(|(r, v)| *r == GC_RS_CONFIG && v & GC_RS_DEST_TILED != 0).count()
        })
        .sum()
}

/// One frame: a draw that samples `t`; level 0's address in the descriptor.
fn frame(t: &Tex, gpu: u64) -> u64 {
    let stream = draw(t);
    let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
    let at = u64::from(d[texdesc_lod_addr(0) as usize / 4]);
    assert_eq!(at, gpu + u64::from(t.layout().level[0].off), "the descriptor's base is the owned storage");
    at
}

/// The whole case of one texture: upload, storage, read-back, sub-image,
/// and the base address and the texels kept in place across frames.
fn check(t: &Tex) {
    let layout = t.layout();
    let bytes = layout.bytes as usize;
    let (gpu, size) = upload(t);
    assert_eq!(read_gpu(gpu, bytes), expected(t, |_, _, _, _| 0), "the storage after the uploads");
    let first = frame(t, gpu);
    for n in 2..=4u32 {
        if n == 3 {
            /* a sub-image between frames 2 and 3, cut by tiles on every side */
            let rect = (1, 2, t.w - 3, t.h - 3);
            let last = level_layers(t, 0) - 1;
            sub_image(t, 1, 0, last, rect);
            let (x0, y0, w, h) = rect;
            let salt = move |l: u32, layer: u32, x: u32, y: u32| {
                u32::from(l == 0 && layer == last && x >= x0 && x < x0 + w && y >= y0 && y < y0 + h)
            };
            assert_eq!(read_gpu(gpu, bytes), expected(t, salt), "the sub-image is written in place");
        }
        let ev0 = with_platform(|p| p.events.len());
        let kicks0 = with_platform(|p| p.kicks.len());
        let again = frame(t, gpu);
        assert_eq!(again, first, "frame {n}: the base address moved");
        assert_eq!(big_events(ev0, size), vec![], "frame {n}: a pool allocation or free of the texture's size");
        assert_eq!(tiled_rs_kicks(kicks0), 0, "frame {n}: an RS kick with a tiled destination");
        if n >= 3 {
            let rect = (1, 2, t.w - 3, t.h - 3);
            let last = level_layers(t, 0) - 1;
            let (x0, y0, w, h) = rect;
            let salt = move |l: u32, layer: u32, x: u32, y: u32| {
                u32::from(l == 0 && layer == last && x >= x0 && x < x0 + w && y >= y0 && y < y0 + h)
            };
            assert_eq!(read_gpu(gpu, bytes), expected(t, salt), "frame {n}: the new texels, in place");
        }
    }
}

#[test]
fn a_mipmapped_cube_stays_in_place_across_frames() {
    on_gc7000(|| check(&CUBE));
}

#[test]
fn a_mipmapped_array_stays_in_place_across_frames() {
    on_gc7000(|| check(&ARRAY));
}

#[test]
fn a_mipmapped_volume_stays_in_place_across_frames() {
    on_gc7000(|| check(&VOLUME));
}

#[test]
fn a_64_bit_texture_stays_in_place_across_frames() {
    on_gc7000(|| check(&WIDE64));
}

#[test]
fn a_128_bit_texture_stays_in_place_across_frames() {
    on_gc7000(|| check(&WIDE128));
}

/* ---- a rendered-into, vertex-sampled 2D texture --------------------------- */

const MAP: u32 = 16;
const VS_MAP: &str = "attribute vec4 p;\nuniform sampler2D s;\nvarying vec4 c;\nvoid main() { c = texture2D(s, vec2(0.5, 0.5)); gl_Position = p; }\n";
const FS_MAP: &str = "precision mediump float;\nvarying vec4 c;\nvoid main() { gl_FragColor = c; }\n";
const VS_PLAIN: &str = "attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS_PLAIN: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.5, 0.25, 0.125, 1.0); }\n";

fn program2(vs: &str, fs: &str) -> GLuint {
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

fn quad(p: GLuint, size: u32) {
    // SAFETY: plain GL calls; QUAD is a static.
    unsafe {
        glViewport(0, 0, size as GLsizei, size as GLsizei);
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
    }
    no_error("quad");
}

#[test]
fn a_rendered_vertex_sampled_2d_texture_stays_in_place_across_frames() {
    on_gc7000(|| {
        let before = allocations();
        let mut tex: GLuint = 0;
        let mut fbo: GLuint = 0;
        let texels = vec![0x40u8; (MAP * MAP * 4) as usize];
        // SAFETY: plain GL calls; `texels` holds the 16x16 RGBA8 image.
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glGenTextures(1, &mut tex);
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, tex);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA as GLint,
                MAP as GLsizei,
                MAP as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                texels.as_ptr().cast(),
            );
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        no_error("the map");
        let bytes = Tex {
            id: 6,
            target: GL_TEXTURE_2D,
            kind: Kind::Tex2D,
            internal: GL_RGBA8,
            format: GL_RGBA,
            data_type: GL_UNSIGNED_BYTE,
            bpp: 4,
            w: MAP,
            h: MAP,
            layers: 1,
            levels: 1,
            sampler: "sampler2D",
            coord: "vec2(0.5, 0.5)",
        }
        .layout()
        .bytes as usize;
        let new: Vec<(u64, usize)> =
            allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
        assert!(!new.is_empty(), "the map's owned storage was allocated: {new:x?}");
        let size = new[0].1;
        let plain = program2(VS_PLAIN, FS_PLAIN);
        let sampling = program2(VS_MAP, FS_MAP);
        let carveout = || {
            let mut s = yakogl::vivante::mipmap::YakoglGcFallbackStats::default();
            // SAFETY: a valid out pointer.
            assert_eq!(unsafe { yakogl::vivante::mipmap::yakogl_gc_fallback_stats(&mut s) }, 0);
            s.carveout_cpu_bytes
        };
        for n in 1..=4u32 {
            let (ev0, kicks0, cpu0) = (with_platform(|p| p.events.len()), with_platform(|p| p.kicks.len()), carveout());
            // SAFETY: plain GL calls.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, fbo);
                quad(plain, MAP);
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                quad(sampling, 64);
                glFinish();
            }
            no_error("frame");
            let stream: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
            /* the render target's address, and the vertex sampler's level 0 */
            let rt = stream
                .iter()
                .filter(|(r, v)| *r == pe_pipe_color_addr(0) && in_storage(&new, *v))
                .map(|(_, v)| u64::from(*v))
                .next_back()
                .unwrap_or_else(|| panic!("frame {n}: no render into the map's storage"));
            let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
            let at = u64::from(d[texdesc_lod_addr(0) as usize / 4]);
            assert_eq!(at, rt, "frame {n}: the vertex descriptor's base is the render target's storage");
            if n >= 2 {
                assert_eq!(tiled_rs_kicks(kicks0), 0, "frame {n}: an RS kick with a tiled destination");
                assert_eq!(carveout() - cpu0, 0, "frame {n}: carveout_cpu_bytes grew");
                assert_eq!(big_events(ev0, size), vec![], "frame {n}: a pool allocation or free of the map's size");
                let rs_kicker = stream.iter().filter(|(r, _)| *r == GC_RS_KICKER).count();
                assert_eq!(rs_kicker, 0, "frame {n}: an RS kick (GC_RS_KICKER) for a copy");
            }
        }
    });
}

fn in_storage(allocs: &[(u64, usize)], v: u32) -> bool {
    allocs.iter().any(|(g, s)| (*g..*g + *s as u64).contains(&u64::from(v)))
}

/* ---- the owned counterparts of gc_tiled_copy_reuse's four cases ------------
 *
 * gc_tiled_copy_reuse samples a 16x16 RGBA8 texture in the vertex stage and
 * asks of the twin: kept across draws, new after a TexSubImage, new after a
 * render, made by the RS with no finish. With owned storage the same texture
 * has no twin: each case holds that the descriptor's base stays the one
 * storage, and the texels and the render land in it.
 */

const SIZE: u32 = 16;

fn texel2(x: u32, y: u32, salt: u32) -> [u8; 4] {
    [x as u8, y as u8, salt as u8, 0xff]
}

/// A 16x16 RGBA8 texture on unit 0, NEAREST, uploaded with `salt`.
fn make_vs_texture(salt: u32) -> GLuint {
    let mut t: GLuint = 0;
    let img: Vec<u8> = (0..SIZE).flat_map(|y| (0..SIZE).flat_map(move |x| texel2(x, y, salt))).collect();
    // SAFETY: plain GL calls; `img` holds 16x16 RGBA texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            SIZE as GLsizei,
            SIZE as GLsizei,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            img.as_ptr().cast(),
        );
    }
    no_error("make texture");
    t
}

/// Size of the one allocation made since `before`: the texture's storage.
fn storage_size(before: &[(u64, usize)]) -> usize {
    let bytes = (SIZE * SIZE * 4) as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation for the texture: {new:x?}");
    new[0].1
}

/// The level 0 address of the descriptor in slot 0 of `stream`.
fn base_of(stream: &[(u32, u32)]) -> u64 {
    let d = descriptor(stream, 0).expect("a descriptor in slot 0");
    u64::from(d[texdesc_lod_addr(0) as usize / 4])
}

/// One quad whose vertex stage samples unit 0, then glFinish: the stream and
/// the descriptor's base.
fn draw_vs() -> (Vec<(u32, u32)>, u64) {
    let sampling = program2(VS_MAP, FS_MAP);
    let kicks0 = with_platform(|p| p.kicks.len());
    quad(sampling, 64);
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    no_error("glFinish");
    let stream: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
    assert!(!stream.is_empty(), "the quad produced no kick");
    let at = base_of(&stream);
    (stream, at)
}

/// Texel (x, y) of the 16x16 4x4-tiled level at `gpu`.
fn tiled_texel(gpu: u64, x: u32, y: u32) -> [u8; 4] {
    read_gpu(gpu + tiled_at(x, y, SIZE, 4) as u64, 4).try_into().unwrap()
}

fn assert_level(what: &str, gpu: u64, want: impl Fn(u32, u32) -> [u8; 4]) {
    for y in 0..SIZE {
        for x in 0..SIZE {
            assert_eq!(tiled_texel(gpu, x, y), want(x, y), "{what}: texel ({x}, {y}) at 0x{gpu:x}");
        }
    }
}

/// Copy test 1: an unchanged vertex-sampled texture is sampled from the same
/// storage across draws, with no RS copy and no pool traffic.
#[test]
fn an_unchanged_vertex_sampled_texture_keeps_its_storage_across_draws() {
    on_gc7000(|| {
        let before_allocs = allocations();
        make_vs_texture(1);
        let size = storage_size(&before_allocs);
        let (_, first) = draw_vs();
        assert_level("first draw", first, |x, y| texel2(x, y, 1));
        for n in 2..=4 {
            let (ev0, kicks0) = (with_platform(|p| p.events.len()), with_platform(|p| p.kicks.len()));
            let (_, again) = draw_vs();
            assert_eq!(big_events(ev0, size), vec![], "draw {n}: a pool allocation or free of the texture's size");
            assert_eq!(again, first, "draw {n} of an unchanged texture moved the base");
            assert_eq!(tiled_rs_kicks(kicks0), 0, "draw {n}: an RS kick with a tiled destination");
        }
        assert_level("after four draws", first, |x, y| texel2(x, y, 1));
    });
}

/// Copy test 2: a TexSubImage2D is written in place; the next draw samples
/// the same storage, which holds the new texel, and makes no copy.
#[test]
fn a_texsubimage_write_lands_in_the_same_storage() {
    on_gc7000(|| {
        let before_allocs = allocations();
        make_vs_texture(1);
        let size = storage_size(&before_allocs);
        let (_, before) = draw_vs();
        assert_eq!(draw_vs().1, before, "the unchanged texture moved");
        let patch = [0xaau8, 0xbb, 0xcc, 0xff];
        // SAFETY: a 1x1 RGBA texel at (5, 6) of the bound texture.
        unsafe { glTexSubImage2D(GL_TEXTURE_2D, 0, 5, 6, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, patch.as_ptr().cast()) };
        no_error("glTexSubImage2D");
        let (ev0, kicks0) = (with_platform(|p| p.events.len()), with_platform(|p| p.kicks.len()));
        let (_, after) = draw_vs();
        assert_eq!(after, before, "a CPU write moved the texture's base");
        assert_eq!(tiled_rs_kicks(kicks0), 0, "an RS copy after the write");
        assert_eq!(big_events(ev0, size), vec![], "a pool allocation or free of the texture's size after the write");
        assert_level("after the write", after, |x, y| if (x, y) == (5, 6) { patch } else { texel2(x, y, 1) });
        assert_eq!(draw_vs().1, after, "the written texture moved with no new write");
    });
}

fn render_target(t: GLuint) -> GLuint {
    let mut fb: GLuint = 0;
    // SAFETY: plain GL calls; `t` is complete and renderable (RGBA8).
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
    }
    fb
}

/// Copy test 3: a glClear into the texture renders into its storage; the
/// vertex stage samples that same storage (no new copy).
#[test]
fn a_render_into_the_texture_is_sampled_in_place() {
    on_gc7000(|| {
        let t = make_vs_texture(1);
        let (_, before) = draw_vs();
        let fb = render_target(t);
        let kicks0 = with_platform(|p| p.kicks.len());
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
            glClearColor(0.5, 0.25, 0.125, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glFinish();
        }
        no_error("render into the texture");
        let clear: Vec<(u32, u32)> = with_platform(|p| p.kicks[kicks0..].iter().flat_map(|k| writes(k)).collect());
        let (_, after) = draw_vs();
        assert_eq!(after, before, "a render into the texture moved its base");
        let rt: Vec<u32> = clear.iter().filter(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| *v).collect();
        if let Some(rt) = rt.last() {
            assert_eq!(u64::from(*rt), before, "the clear is drawn into the sampled storage");
        }
        assert_eq!(draw_vs().1, after, "the storage moved with no new render");
    });
}

/// Copy test 4 (glmark2 terrain's shape): a draw into the texture, then a
/// draw whose vertex stage samples it, with no glFinish between. Owned: one
/// kick, no RS operation, no finish, the sampling draw reads the render's
/// storage.
#[test]
fn a_render_into_the_texture_needs_no_rs_copy_and_no_finish() {
    on_gc7000(|| {
        let t = make_vs_texture(1);
        let (_, before) = draw_vs();
        let plain = program2(VS_PLAIN, FS_PLAIN);
        let sampling = program2(VS_MAP, FS_MAP);
        let fb = render_target(t);
        let kicks0 = with_platform(|p| p.kicks.len());
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            quad(plain, SIZE);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        let finishes0 = yakogl::vivante::backend::gc_finishes();
        quad(sampling, 64);
        assert_eq!(yakogl::vivante::backend::gc_finishes(), finishes0, "the draw after the render waited for the GPU");
        // SAFETY: plain GL call.
        unsafe { glFinish() };
        let kicks = with_platform(|p| p.kicks[kicks0..].to_vec());
        assert_eq!(kicks.len(), 1, "the render and the draw are one kick");
        let w = writes(&kicks[0]);
        let colour: Vec<u32> = w.iter().filter(|(r, _)| *r == pe_pipe_color_addr(0)).map(|(_, v)| *v).collect();
        let storage = *colour.first().expect("the render names no colour surface");
        assert_ne!(colour.last(), Some(&storage), "the sampling draw is drawn into the window");
        assert_eq!(u64::from(storage), before, "the render is drawn into the sampled storage");
        assert_eq!(base_of(&w), before, "the vertex descriptor's base is the render's storage");
        assert!(!w.iter().any(|(r, _)| *r == GC_RS_KICKER), "an RS copy recorded between the draws");
    });
}
