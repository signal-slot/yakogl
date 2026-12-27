// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a GL_R32F colour cube and a GL_R32F
//! 2D array live in owned tiled storage, while a DEPTH_COMPONENT32F cube
//! and 2D array stay the GL core's linear chain (issue #24,
//! docs/notes/gc-tiled-storage.md).
//!
//! The GL core stores every depth texture as `GLES_TEXFMT_R32F` texels, the
//! texel format of a GL_R32F colour texture too, and the back end's
//! `owned_layout` question names only the texel format. So the back end
//! (`vivante::owned::layout_of`) owns the R32F class like any other colour
//! class, and the GL core, which alone knows the internal format, never asks
//! it about a depth or depth-stencil texture (`gl::texture::owned_layout_of`).
//! With `vivante::owned::set_enabled(true)` this file checks that
//!
//! - a mipmapped GL_R32F cube and a mipmapped GL_R32F 2D array are laid out
//!   as `owned::layout_of` says: their storage is the texels 4x4-tiled at
//!   the layout's offsets, `read_texels` gives every texel back exactly, a
//!   draw that samples them programs a TILED descriptor whose every level's
//!   address is in that storage, and no tiled copy of them exists
//!   (`tiled_copy::lookup` finds none and no other allocation holds their
//!   texels);
//! - a DEPTH_COMPONENT32F cube and 2D array of a class `owned::layout_of`
//!   would own keep their texels in linear rows, are sampled from those rows
//!   (LINEAR, `EXT_R32F`) without a compare and from the D24X8 tiled copy
//!   with one, as before, and a face's or layer's depth plane resolves into
//!   its own linear rows.
//!
//! The host OSAL runs no GPU; the pictures are the board's to say.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_r32f
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::{
    owned_layout, read_texels, GlesTextureBind, TexelRect, GLES_TEXFMT_R32F, GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY,
    GLES_TEXTYPE_CUBE,
};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::gc_depth_resolve;
use yakogl::vivante::depth_sample::GC_TEX_FORMAT_D24X8;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) ------------ */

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
/// storage on, and a fresh 64x64 context; the switch is put back as it was.
fn on_gc7000(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let (ctx, was) = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* before any texture has storage */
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
        /* leaked, not freed, as in gc_tiled_storage_upload.rs */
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

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

/// One quad whose fragment shader declares `sampler` as `s` on unit 0 and
/// writes `look` (a vec4): the last kick's writes.
fn draw(sampler: &str, look: &str) -> Vec<(u32, u32)> {
    let vs = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
    let fs = format!(
        "#version 300 es\nprecision highp float;\nuniform highp {sampler} s;\nout vec4 o;\nvoid main() {{ o = {look}; }}\n"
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
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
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

/// The words of slot `slot`'s descriptor in a kick's writes, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

fn word(d: &[u32], reg: u32) -> u32 {
    d[reg as usize / 4]
}

/// What the GL core holds for texture name `tex`: its storage (GPU address,
/// size), its level offsets and its level 0 row pitch in texels.
struct Storage {
    gpu: u64,
    size: usize,
    level_off: Vec<u32>,
    pitch0: u32,
    height: u32,
}

fn storage(tex: GLuint) -> Storage {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, tex).expect("a texture name");
    let t = c.texture_object(slot).expect("a texture object");
    Storage {
        gpu: t.mem.gpu,
        size: t.mem.size,
        level_off: t.level_off.to_vec(),
        pitch0: t.level_pitch_at(0),
        height: t.height,
    }
}

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/* ---- the GL_R32F colour textures ---------------------------------------- */

/// A GL_R32F colour texture of this file.
#[derive(Clone, Copy)]
struct Tex {
    /// Tells the textures apart in their texels.
    id: u32,
    target: GLenum,
    kind: Kind,
    type_: u8,
    w: u32,
    h: u32,
    /// An array's layers; 1 for a cube.
    layers: u32,
    levels: u8,
    sampler: &'static str,
    look: &'static str,
}

impl Tex {
    /// What `owned::layout_of` (the back end's answer to the GL core) says.
    fn layout(&self) -> Layout {
        owned::layout_of(self.type_, GLES_TEXFMT_R32F, self.w, self.h, self.level_layers(), self.levels)
            .expect("the R32F colour class is owned")
    }

    /// Layers every level holds: six faces, or the array's layers.
    fn level_layers(&self) -> u32 {
        if self.kind == Kind::Cube {
            6
        } else {
            self.layers
        }
    }
}

const CUBE: Tex = Tex {
    id: 1,
    target: GL_TEXTURE_CUBE_MAP,
    kind: Kind::Cube,
    type_: GLES_TEXTYPE_CUBE,
    w: 8,
    h: 8,
    layers: 1,
    levels: 4,
    sampler: "samplerCube",
    look: "texture(s, vec3(0.3, 0.5, 0.7))",
};

const ARRAY: Tex = Tex {
    id: 2,
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    type_: GLES_TEXTYPE_2D_ARRAY,
    w: 8,
    h: 4,
    layers: 3,
    levels: 4,
    sampler: "sampler2DArray",
    look: "texture(s, vec3(0.3, 0.5, 1.0))",
};

fn level_size(t: &Tex, l: u32) -> (u32, u32) {
    ((t.w >> l).max(1), (t.h >> l).max(1))
}

/// Texel (x, y) of layer `layer` of level `l` of `t`: a float exact in f32
/// that names all of them, never 0 (told from the padding).
fn value(t: &Tex, l: u32, layer: u32, x: u32, y: u32) -> f32 {
    1.0 + (t.id * 4096 + l * 512 + layer * 64 + y * 8 + x) as f32
}

/// One layer of level `l` of `t` as GL takes it: rows back to back.
fn image(t: &Tex, l: u32, layer: u32) -> Vec<f32> {
    let (w, h) = level_size(t, l);
    (0..h).flat_map(|y| (0..w).map(move |x| value(t, l, layer, x, y))).collect()
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of 4-byte
/// texels: tiles row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * 4) as usize
}

/// What the owned storage of `t` holds after the uploads: each texel tiled
/// in its layer at the layout's offset, zero in every padding byte.
fn expected(t: &Tex) -> Vec<u8> {
    let layout = t.layout();
    let mut out = vec![0u8; layout.bytes as usize];
    for l in 0..u32::from(t.levels) {
        let lv = &layout.level[l as usize];
        let (lw, lh) = level_size(t, l);
        assert_eq!((lv.width, lv.height, lv.layers), (lw, lh, t.level_layers()), "level {l} of the layout");
        for layer in 0..lv.layers {
            let at = lv.off as usize + (layer * lv.layer_stride) as usize;
            for y in 0..lh {
                for x in 0..lw {
                    let o = at + tiled_at(x, y, lv.padded_width);
                    out[o..o + 4].copy_from_slice(&value(t, l, layer, x, y).to_le_bytes());
                }
            }
        }
    }
    out
}

/// Make `t` on unit 0, every level uploaded: a cube face by face with
/// glTexImage2D, an array a level at a time with glTexImage3D. NEAREST
/// filters (R32F is not filterable). Returns the name.
fn upload(t: &Tex) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        for l in 0..u32::from(t.levels) {
            let (lw, lh) = level_size(t, l);
            let (wi, hi, li) = (lw as GLsizei, lh as GLsizei, l as GLint);
            match t.kind {
                Kind::Cube => {
                    for face in 0..6 {
                        let img = image(t, l, face);
                        let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                        glTexImage2D(target, li, GL_R32F as GLint, wi, hi, 0, GL_RED, GL_FLOAT, img.as_ptr().cast());
                    }
                }
                _ => {
                    let img: Vec<f32> = (0..t.layers).flat_map(|k| image(t, l, k)).collect();
                    let d = t.layers as GLsizei;
                    glTexImage3D(t.target, li, GL_R32F as GLint, wi, hi, d, 0, GL_RED, GL_FLOAT, img.as_ptr().cast());
                }
            }
            no_error(&format!("upload of level {l}"));
        }
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, GL_NEAREST_MIPMAP_NEAREST as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    no_error("texture");
    name
}

/// The whole case of one GL_R32F colour texture.
fn check_r32f(t: &Tex) {
    let layout = t.layout();
    let name = upload(t);
    let s = storage(name);

    /* the GL core laid the storage out as the back end owns it */
    assert_eq!(s.gpu % u64::from(layout.align), 0, "the storage starts on the layout's alignment");
    assert!(s.size >= layout.bytes as usize, "the storage holds the layout's {} bytes: {}", layout.bytes, s.size);
    for l in 0..usize::from(t.levels) {
        assert_eq!(s.level_off[l], layout.level[l].off, "level {l}'s offset is the owned layout's");
    }
    assert_eq!(read_gpu(s.gpu, layout.bytes as usize), expected(t), "the storage: the texels 4x4-tiled");

    /* read_texels: every texel of every level and layer, exactly */
    let cpu = with_platform(|p| p.allocs[&s.gpu].mem.as_ptr() as *const c_void);
    let b = GlesTextureBind {
        format: GLES_TEXFMT_R32F,
        type_: t.type_,
        layers: t.level_layers() as u16,
        base_gpu: s.gpu,
        cpu,
        width: t.w,
        height: t.h,
        bytes: s.size as u32,
        mip_levels: t.levels,
        owned: 1,
        ..GlesTextureBind::ZERO
    };
    for l in 0..u32::from(t.levels) {
        let (lw, lh) = level_size(t, l);
        for layer in 0..t.level_layers() {
            let mut got = vec![f32::NAN; (lw * lh) as usize];
            let r = TexelRect { level: l as u8, layer, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
            // SAFETY: `got` holds lh rows of lw floats; `b` names the live storage.
            unsafe { read_texels(&b, &r, got.as_mut_ptr().cast(), lw * 4) };
            let want = image(t, l, layer);
            assert_eq!(
                got.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                want.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
                "read_texels: level {l} layer {layer}"
            );
        }
    }

    /* the draw: a TILED descriptor whose levels are in the storage */
    let stream = draw(t.sampler, t.look);
    let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
    assert_eq!(
        word(&d, GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "ADDRESSING TILED"
    );
    assert_eq!(word(&d, GC_TEXDESC_CONFIG1) & texdesc_format_ext(0x3f), GC_TEX_FORMAT_EXT_R32F, "FORMAT_EXT R32F");
    assert_eq!(word(&d, GC_TEXDESC_LINEAR_STRIDE), layout.level[0].pitch, "LINEAR_STRIDE: level 0's padded row");
    assert_eq!(word(&d, GC_TEXDESC_SLICE), layout.level[0].layer_stride, "SLICE: level 0's layer stride");
    for l in 0..u32::from(t.levels) {
        assert_eq!(
            u64::from(word(&d, texdesc_lod_addr(l))),
            s.gpu + u64::from(layout.level[l as usize].off),
            "level {l}'s address: in the storage, at the layout's offset"
        );
    }

    /* no tiled copy: none in tiled_copy's table, and no other allocation
     * holds the first tile row of level 0 (which a copy starts with) */
    let b = GlesTextureBind { cpu: core::ptr::null(), ..b };
    assert!(yakogl::vivante::tiled_copy::lookup(&b, 0).is_none(), "no tiled copy of the texture");
    let want = expected(t);
    let key = &want[..16];
    for (a, size) in allocations() {
        if a == s.gpu {
            continue;
        }
        let mem = read_gpu(a, size);
        assert!(
            !mem.windows(key.len()).any(|w| w == key),
            "the allocation at 0x{a:x} ({size} bytes) holds the texture's texels: a copy"
        );
    }
    assert_eq!(read_gpu(s.gpu, layout.bytes as usize), want, "the storage after the draw");
}

#[test]
fn a_mipmapped_gl_r32f_colour_cube_is_owned_and_reads_back_exactly() {
    on_gc7000(|| check_r32f(&CUBE));
}

#[test]
fn a_mipmapped_gl_r32f_colour_array_is_owned_and_reads_back_exactly() {
    on_gc7000(|| check_r32f(&ARRAY));
}

/// The back end owns the R32F class of every type it owns: a GL_R32F 2D
/// texture, cube and 2D array alike (the GL core keeps depth away).
#[test]
fn the_hook_owns_the_r32f_class() {
    on_gc7000(|| {
        for (type_, layers) in [(GLES_TEXTYPE_2D, 1), (GLES_TEXTYPE_CUBE, 6), (GLES_TEXTYPE_2D_ARRAY, 3)] {
            assert!(owned_layout(type_, GLES_TEXFMT_R32F, 8, 8, layers, 4).is_some(), "type {type_}: owned");
        }
    });
}

/* ---- depth cubes and arrays: linear ------------------------------------- */

const SIDE: u32 = 8;

const FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Layered {
    Cube,
    Array,
}

impl Layered {
    fn images(self) -> u32 {
        match self {
            Layered::Cube => 6,
            Layered::Array => 3,
        }
    }

    fn type_(self) -> u8 {
        match self {
            Layered::Cube => GLES_TEXTYPE_CUBE,
            Layered::Array => GLES_TEXTYPE_2D_ARRAY,
        }
    }

    fn target(self) -> GLenum {
        match self {
            Layered::Cube => GL_TEXTURE_CUBE_MAP,
            Layered::Array => GL_TEXTURE_2D_ARRAY,
        }
    }
}

/// The depth the test puts into image `k` at (x, y): a ramp from 0.5 up,
/// exact in f32.
fn image_depth(k: u32, x: u32, y: u32) -> f32 {
    (k * 256 + y * 16 + x) as f32 / 65536.0 + 0.5
}

fn depth_rows(f: impl Fn(u32, u32) -> f32) -> Vec<f32> {
    (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect()
}

/// A one-level `SIDE` x `SIDE` DEPTH_COMPONENT24 (fixed-point, so the shadow compare uses the D24X8 copy) cube or 3-layer array on
/// unit 0, image k holding `image_depth(k)`, uploaded through GL.
fn depth_texture(kind: Layered) -> GLuint {
    let mut tex = 0;
    let s = SIDE as GLsizei;
    let all: Vec<f32> = (0..kind.images()).flat_map(|k| depth_rows(|x, y| image_depth(k, x, y))).collect();
    // SAFETY: plain GL calls; the images hold their texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut tex);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(kind.target(), tex);
        let fmt = (GL_DEPTH_COMPONENT24 as GLint, GL_DEPTH_COMPONENT, GL_FLOAT);
        match kind {
            Layered::Cube => {
                for (k, face) in FACES.iter().enumerate() {
                    let img = &all[k * (SIDE * SIDE) as usize..];
                    /* defined as UNSIGNED_INT (a fixed-point depth texture), filled as floats */
                    glTexImage2D(*face, 0, fmt.0, s, s, 0, fmt.1, GL_UNSIGNED_INT, std::ptr::null());
                    glTexSubImage2D(*face, 0, 0, 0, s, s, fmt.1, fmt.2, img.as_ptr().cast());
                }
            }
            Layered::Array => {
                let n = kind.images() as GLsizei;
                glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, fmt.0, s, s, n, 0, fmt.1, GL_UNSIGNED_INT, std::ptr::null());
                glTexSubImage3D(GL_TEXTURE_2D_ARRAY, 0, 0, 0, 0, s, s, n, fmt.1, fmt.2, all.as_ptr().cast());
            }
        }
        glTexParameteri(kind.target(), GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(kind.target(), GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    no_error(&format!("a {kind:?} depth texture"));
    tex
}

/// Image `layer` of level 0 of depth texture `tex` read from its linear
/// rows: image k's row y at row k * height + y of the level.
fn linear_image(tex: GLuint, layer: u32) -> Vec<f32> {
    let s = storage(tex);
    let row = |y: u32| u64::from(s.level_off[0]) + u64::from((layer * s.height + y) * s.pitch0 * 4);
    (0..SIDE)
        .flat_map(|y| {
            let b = read_gpu(s.gpu + row(y), (SIDE * 4) as usize);
            b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect::<Vec<_>>()
        })
        .collect()
}

/// The GL core did not lay depth texture `tex` out as the back end would
/// own its class: the class is owned (the hook alone cannot tell it from
/// GL_R32F), the storage is shorter than the owned layout and every image's
/// texels are in the linear rows.
fn assert_linear(kind: Layered, tex: GLuint, what: &str) {
    let o = owned::layout_of(kind.type_(), GLES_TEXFMT_R32F, SIDE, SIDE, kind.images(), 1)
        .expect("the back end owns the R32F class of this type");
    let s = storage(tex);
    assert!(
        s.size < o.bytes as usize,
        "{what}: the storage ({} bytes) is the linear chain, not the owned layout ({} bytes)",
        s.size,
        o.bytes
    );
    assert_eq!(s.pitch0, SIDE, "{what}: level 0's rows are the image's width");
    for k in 0..kind.images() {
        assert_eq!(
            linear_image(tex, k),
            depth_rows(|x, y| image_depth(k, x, y)),
            "{what}: image {k} in its linear rows"
        );
    }
}

const FORMAT_FIELD: u32 = texdesc_format(0x1f);
const ADDRESSING_FIELD: u32 = texdesc_addressing_mode(0x3);

fn look(kind: Layered, shadow: bool) -> (&'static str, &'static str) {
    match (kind, shadow) {
        (Layered::Cube, false) => ("samplerCube", "vec4(texture(s, vec3(1.0, 0.0, 0.0)).r)"),
        (Layered::Array, false) => ("sampler2DArray", "vec4(texture(s, vec3(0.5, 0.5, 1.0)).r)"),
        (Layered::Cube, true) => ("samplerCubeShadow", "vec4(texture(s, vec4(1.0, 0.0, 0.0, 0.5)))"),
        (Layered::Array, true) => ("sampler2DArrayShadow", "vec4(texture(s, vec4(0.5, 0.5, 1.0, 0.5)))"),
    }
}

/// A depth cube and a depth 2D array stay linear, and are sampled as they
/// were with the owned path off: from their linear rows as `EXT_R32F`
/// without a compare, from the D24X8 tiled copy with one.
#[test]
fn depth_cubes_and_arrays_stay_linear_and_sample_as_before() {
    for kind in [Layered::Cube, Layered::Array] {
        on_gc7000(|| {
            let tex = depth_texture(kind);
            assert_linear(kind, tex, &format!("{kind:?}"));
            let s = storage(tex);

            let (sampler, look_) = look(kind, false);
            let d = descriptor(&draw(sampler, look_), 0).expect("a descriptor in slot 0");
            let what = format!("{kind:?}, no compare");
            assert_ne!(
                word(&d, GC_TEXDESC_CONFIG0) & ADDRESSING_FIELD,
                texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                "{what}: not TILED"
            );
            assert_eq!(
                word(&d, GC_TEXDESC_CONFIG1) & texdesc_format_ext(0x3f),
                GC_TEX_FORMAT_EXT_R32F,
                "{what}: FORMAT_EXT R32F"
            );
            assert_eq!(
                u64::from(word(&d, texdesc_lod_addr(0))),
                s.gpu + u64::from(s.level_off[0]),
                "{what}: level 0 is the linear storage"
            );
            assert_eq!(word(&d, GC_TEXDESC_LINEAR_STRIDE), SIDE * 4, "{what}: LINEAR_STRIDE the image's row");

            // SAFETY: plain GL calls on the bound texture.
            unsafe {
                glTexParameteri(kind.target(), GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE as GLint);
                glTexParameteri(kind.target(), GL_TEXTURE_COMPARE_FUNC, GL_LEQUAL as GLint);
            }
            no_error("compare state");
            let (sampler, look_) = look(kind, true);
            let d = descriptor(&draw(sampler, look_), 0).expect("a descriptor in slot 0");
            let what = format!("{kind:?}, GL_LEQUAL");
            assert_eq!(
                word(&d, GC_TEXDESC_CONFIG0) & FORMAT_FIELD,
                texdesc_format(GC_TEX_FORMAT_D24X8),
                "{what}: CONFIG0 FORMAT D24X8"
            );
            assert_eq!(
                word(&d, GC_TEXDESC_CONFIG0) & ADDRESSING_FIELD,
                texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
                "{what}: the D24X8 tiled copy"
            );
            let lod0 = u64::from(word(&d, texdesc_lod_addr(0)));
            assert!(
                lod0 < s.gpu || lod0 >= s.gpu + s.size as u64,
                "{what}: sampled from the copy, not the texture's storage"
            );
            /* the copy holds image 0's D24X8 words, 4x4-tiled */
            let copy = words_at(lod0, 16);
            let want: Vec<u32> =
                (0..16u32).map(|i| yakogl::vivante::tiled_copy::depth24_word(image_depth(0, i % 4, i / 4))).collect();
            assert_eq!(copy, want, "{what}: the copy's first tile");
            assert_linear(kind, tex, &format!("{kind:?} after the draws"));
        });
    }
}

/// A framebuffer with image `k` of `tex` at the depth attachment and an
/// `SIDE` x `SIDE` colour renderbuffer; left bound. (framebuffer, renderbuffer).
fn depth_target(tex: GLuint, kind: Layered, k: u32) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match kind {
            Layered::Cube => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, FACES[k as usize], tex, 0),
            Layered::Array => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, tex, 0, k as GLint),
        }
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, SIDE as GLsizei, SIDE as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        no_error("the depth target");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    (fb, rb)
}

/// The depth plane the GC back end keeps for depth texture `tex`.
fn plane(tex: GLuint) -> Vec<f32> {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, names::Kind::Texture, tex).expect("a texture name");
    let id = context::ds_object_id(c.texture_object(slot).expect("a texture object").serial, true);
    let mut v = vec![-1.0f32; (SIDE * SIDE) as usize];
    // SAFETY: `SIDE` rows of `SIDE` floats.
    let r = unsafe { gc_depth_resolve(id, v.as_mut_ptr(), SIDE, SIDE, SIDE) };
    assert_eq!(r, 0, "the back end holds a depth plane of the texture");
    v
}

/// Image 0 (a face, a layer) of a depth cube and of a depth 2D array drawn
/// into, then a CPU write of another image (which settles the texture):
/// the plane resolves into image 0's own linear rows, and the other images'
/// rows are untouched.
#[test]
fn a_depth_face_and_layer_resolve_into_their_linear_rows() {
    const CLEAR: f32 = 0.125;
    for kind in [Layered::Cube, Layered::Array] {
        on_gc7000(|| {
            let tex = depth_texture(kind);
            let (fb, rb) = depth_target(tex, kind, 0);
            // SAFETY: plain GL calls.
            unsafe {
                glViewport(0, 0, SIDE as GLsizei, SIDE as GLsizei);
                glClearDepthf(CLEAR);
                glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
                glFinish();
            }
            no_error("the clear");
            assert_eq!(plane(tex), depth_rows(|_, _| CLEAR), "{kind:?}: the plane");
            /* settle: a one-texel write of the last image with its value */
            let last = kind.images() - 1;
            let v = [image_depth(last, 0, 0)];
            // SAFETY: one float of pixels, a 1x1 sub-image inside the level.
            unsafe {
                glBindTexture(kind.target(), tex);
                match kind {
                    Layered::Cube => glTexSubImage2D(
                        FACES[last as usize],
                        0,
                        0,
                        0,
                        1,
                        1,
                        GL_DEPTH_COMPONENT,
                        GL_FLOAT,
                        v.as_ptr().cast(),
                    ),
                    Layered::Array => glTexSubImage3D(
                        GL_TEXTURE_2D_ARRAY,
                        0,
                        0,
                        0,
                        last as GLint,
                        1,
                        1,
                        1,
                        GL_DEPTH_COMPONENT,
                        GL_FLOAT,
                        v.as_ptr().cast(),
                    ),
                }
            }
            no_error("the settling write");
            let got = linear_image(tex, 0);
            for (i, g) in got.iter().enumerate() {
                assert!((g - CLEAR).abs() <= 0.5 / 16_777_215.0, "{kind:?}: image 0 texel {i}: {g}, want {CLEAR}");
            }
            for k in 1..kind.images() {
                assert_eq!(linear_image(tex, k), depth_rows(|x, y| image_depth(k, x, y)), "{kind:?}: image {k}");
            }
            // SAFETY: names made above.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &fb);
                glDeleteRenderbuffers(1, &rb);
                glDeleteTextures(1, &tex);
            }
        });
    }
}
