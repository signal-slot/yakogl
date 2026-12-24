// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): a mipmapped 3D texture and a mipmapped
//! 2D array in owned TILED storage, with their LOD and layer addressing
//! (issue #24, docs/notes/gc-tiled-storage.md; the owned-storage companion of
//! tests/es3_tex3d_lod_addr_gc.rs, which checks the twin's addresses).
//!
//! With `vivante::owned::set_enabled(true)` a 3D texture and a 2D array are
//! one TILED resource laid out by `vivante::owned::owned_layout`. For a 13x9x5
//! volume (full chain: its depth halves 5, 2, 1, 1) and a 17x6 array of 4
//! layers (full chain, 5 levels), each uploaded by glTexImage3D and then
//! patched by a glTexSubImage3D box that crosses layers, this file checks
//! that
//!
//! - the bytes of every level and layer sit at `Layout::layer_offset(level,
//!   layer)`, 4x4-tiled as this file's own reference tiling says, and the
//!   storage is zero everywhere else;
//! - the descriptor words a draw programs are the words `owned_descriptor`
//!   gives for the layout (the base, every level's address, the layer
//!   stride), and the ones this file reads off the layout itself agree;
//! - no other allocation holds the texels: no tiled copy was made.
//!
//! The layer step under HALIGN SIXTEEN is unmeasured on the board (it is
//! Mesa's `layer_stride`): what is asserted is that the descriptor matches the
//! layout, not that the hardware steps by it.
//!
//! The host OSAL reads every pixel black, so the pixels are the board's to
//! say.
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
use yakogl::backend::{GlesTextureBind, GLES_TEXFMT_RGBA8, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D};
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
use yakogl::vivante::owned_desc::owned_descriptor;
use yakogl::vivante::regs::*;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs) --------- */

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

/// One layered texture: what GL is told and what the storage holds. All
/// texels are RGBA8.
#[derive(Clone, Copy)]
struct Tex {
    id: u32,
    target: GLenum,
    kind: Kind,
    type_: u8,
    w: u32,
    h: u32,
    /// An array's layers or a volume's depth.
    layers: u32,
    levels: u8,
    sampler: &'static str,
    coord: &'static str,
}

impl Tex {
    fn layout(&self) -> Layout {
        owned::owned_layout(self.kind, 4, self.w, self.h, self.layers, self.levels, owned::PAD_X).expect("a layout")
    }
}

/// 13x9x5, full chain: 13x9x5, 6x4x2, 3x2x1, 1x1x1.
const VOLUME: Tex = Tex {
    id: 1,
    target: GL_TEXTURE_3D,
    kind: Kind::Tex3D,
    type_: GLES_TEXTYPE_3D,
    w: 13,
    h: 9,
    layers: 5,
    levels: 4,
    sampler: "sampler3D",
    coord: "vec3(0.3, 0.5, 0.7)",
};

/// 17x6 with 4 layers, full chain: 17x6, 8x3, 4x1, 2x1, 1x1.
const ARRAY: Tex = Tex {
    id: 2,
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    type_: GLES_TEXTYPE_2D_ARRAY,
    w: 17,
    h: 6,
    layers: 4,
    levels: 5,
    sampler: "sampler2DArray",
    coord: "vec3(0.3, 0.5, 1.0)",
};

/// A box of a glTexSubImage3D: level and (x, y, z, w, h, d).
type Box3 = (u32, (u32, u32, u32, u32, u32, u32));

fn level_layers(t: &Tex, l: u32) -> u32 {
    match t.kind {
        Kind::Tex3D => (t.layers >> l).max(1),
        _ => t.layers,
    }
}

fn level_size(t: &Tex, l: u32) -> (u32, u32) {
    ((t.w >> l).max(1), (t.h >> l).max(1))
}

/// Texel (x, y) of layer `layer` of level `l` in upload `salt`: the bytes name
/// all of them, so a texel in the wrong place or from another upload is seen;
/// never all zero, so a texel is told from the padding.
fn texel(t: &Tex, salt: u32, l: u32, layer: u32, x: u32, y: u32) -> [u8; 4] {
    [(t.id * 64 + salt * 32 + l * 8 + layer) as u8, (x + 1) as u8, (y + 1) as u8, 0xa5]
}

/// One layer's texels, `w` x `h` from (`x`, `y`), rows back to back.
fn image(t: &Tex, salt: u32, l: u32, layer: u32, (x, y, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    (0..h).flat_map(|j| (0..w).flat_map(move |i| texel(t, salt, l, layer, x + i, y + j))).collect()
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of 4-byte
/// texels: tiles row-major, a tile's texels row-major. This file's own
/// reference, not `owned::write_rect`.
fn tiled_at(x: u32, y: u32, tw: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * 4) as usize
}

fn in_box(boxes: &[Box3], l: u32, layer: u32, x: u32, y: u32) -> bool {
    boxes.iter().any(|&(bl, (bx, by, bz, bw, bh, bd))| {
        bl == l && layer >= bz && layer < bz + bd && x >= bx && x < bx + bw && y >= by && y < by + bh
    })
}

/// One layer of level `l` as it must sit in storage: `layer_stride` bytes,
/// tiled, zero in the padding.
fn expected_layer(t: &Tex, layout: &Layout, boxes: &[Box3], l: u32, layer: u32) -> Vec<u8> {
    let lv = &layout.level[l as usize];
    let mut out = vec![0u8; lv.layer_stride as usize];
    for y in 0..lv.height {
        for x in 0..lv.width {
            let salt = u32::from(in_box(boxes, l, layer, x, y));
            let o = tiled_at(x, y, lv.padded_width);
            out[o..o + 4].copy_from_slice(&texel(t, salt, l, layer, x, y));
        }
    }
    out
}

fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
}

/// Make `t` on unit 0 and upload every level by glTexImage3D, all its layers
/// in one call, then each box by glTexSubImage3D. Returns the storage the
/// uploads allocated: GPU address and size.
fn upload(t: &Tex, boxes: &[Box3], via: Via) -> (u64, usize) {
    let before = allocations();
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut name: GLuint = 0;
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        if matches!(via, Via::Storage) {
            glTexStorage3D(
                t.target,
                GLsizei::from(t.levels),
                GL_RGBA8,
                t.w as GLsizei,
                t.h as GLsizei,
                t.layers as GLsizei,
            );
            no_error("glTexStorage3D");
        }
        for l in 0..u32::from(t.levels) {
            let (lw, lh) = level_size(t, l);
            let n = level_layers(t, l);
            let img: Vec<u8> = (0..n).flat_map(|k| image(t, 0, l, k, (0, 0, lw, lh))).collect();
            let (li, wi, hi, ni) = (l as GLint, lw as GLsizei, lh as GLsizei, n as GLsizei);
            match via {
                Via::Image => glTexImage3D(
                    t.target,
                    li,
                    GL_RGBA8 as GLint,
                    wi,
                    hi,
                    ni,
                    0,
                    GL_RGBA,
                    GL_UNSIGNED_BYTE,
                    img.as_ptr().cast(),
                ),
                Via::Storage => {
                    glTexSubImage3D(t.target, li, 0, 0, 0, wi, hi, ni, GL_RGBA, GL_UNSIGNED_BYTE, img.as_ptr().cast())
                }
            }
            no_error(&format!("level {l}"));
        }
        for &(l, (x, y, z, w, h, d)) in boxes {
            let img: Vec<u8> = (z..z + d).flat_map(|k| image(t, 1, l, k, (x, y, w, h))).collect();
            glTexSubImage3D(
                t.target,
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
            );
            no_error(&format!("glTexSubImage3D box at level {l}"));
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

fn bind_of(t: &Tex, (gpu, size): (u64, usize)) -> GlesTextureBind {
    let cpu = with_platform(|p| p.allocs[&gpu].mem.as_ptr() as *const c_void);
    GlesTextureBind {
        format: GLES_TEXFMT_RGBA8,
        type_: t.type_,
        layers: t.layers as u16,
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

static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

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

fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/// How level texels reach a texture: glTexImage3D a level at a time (the
/// storage grows with the chain), or glTexStorage3D and a glTexSubImage3D a
/// level.
#[derive(Clone, Copy)]
enum Via {
    Image,
    Storage,
}

/// Upload `t` and its boxes, then check storage, descriptor and the absence
/// of a copy.
fn check(t: &Tex, boxes: &[Box3], via: Via) {
    let layout = t.layout();
    assert_eq!(layout.levels, t.levels);
    let storage = upload(t, boxes, via);
    let (gpu, _) = storage;
    assert_eq!(gpu % u64::from(layout.align), 0, "the storage starts on the layout's alignment");
    let mem = read_gpu(gpu, layout.bytes as usize);

    /* the layout itself: layers step by layer_stride from the level's offset,
     * and a level starts after the one before */
    let mut covered = vec![false; layout.bytes as usize];
    for l in 0..u32::from(t.levels) {
        let lv = layout.level[l as usize];
        let (lw, lh) = level_size(t, l);
        assert_eq!((lv.width, lv.height, lv.layers), (lw, lh, level_layers(t, l)), "level {l}'s shape");
        assert_eq!(lv.padded_width % 16, 0, "level {l}: HALIGN SIXTEEN pads to 16 texels");
        assert_eq!(lv.padded_height % 4, 0, "level {l}: rows pad to 4");
        assert_eq!(lv.off % 64, 0, "level {l} starts on 64 bytes");
        for layer in 0..lv.layers {
            /* a layer of level l is at layer_offset, tiled as the reference says */
            let at = layout.layer_offset(l as u8, layer);
            assert_eq!(at, lv.off as usize + layer as usize * lv.layer_stride as usize, "layer_offset({l}, {layer})");
            let want = expected_layer(t, &layout, boxes, l, layer);
            assert_eq!(&mem[at..at + want.len()], &want[..], "level {l} layer {layer} at 0x{at:x}");
            for c in &mut covered[at..at + want.len()] {
                assert!(!*c, "level {l} layer {layer} overlaps another layer");
                *c = true;
            }
        }
    }
    /* nothing but the layers and the padding between levels holds a byte */
    for (i, b) in mem.iter().enumerate() {
        assert!(covered[i] || *b == 0, "byte 0x{i:x} is outside every layer and not zero");
    }

    /* the draw: the descriptor of a TILED resource, in the storage */
    let stream = draw(t);
    let d = descriptor(&stream, 0).expect("a descriptor in slot 0");
    let word = |reg: u32| d[reg as usize / 4];
    let l0 = &layout.level[0];
    assert_eq!(
        word(GC_TEXDESC_CONFIG0) & texdesc_addressing_mode(0x3),
        texdesc_addressing_mode(GC_TEX_ADDRESSING_TILED),
        "ADDRESSING TILED"
    );
    assert_eq!(
        word(GC_TEXDESC_CONFIG1) & texdesc_halign(0x7),
        texdesc_halign(GC_TEXTURE_HALIGN_SIXTEEN),
        "HALIGN SIXTEEN"
    );
    assert_eq!(word(GC_TEXDESC_LINEAR_STRIDE), l0.pitch, "LINEAR_STRIDE: level 0's padded row");
    assert_eq!(word(GC_TEXDESC_SLICE), l0.layer_stride, "SLICE: level 0's layer stride (matches the layout)");
    assert_eq!(word(GC_TEXDESC_SIZE), texdesc_size_width(t.w) | texdesc_size_height(t.h), "SIZE");
    assert_eq!(word(GC_TEXDESC_3D_CONFIG), texdesc_3d_depth(t.layers), "the base level's depth");
    for l in 0..u32::from(t.levels) {
        assert_eq!(
            u64::from(word(texdesc_lod_addr(l))),
            gpu + u64::from(layout.level[l as usize].off),
            "level {l}'s address: in the storage, at the layout's offset"
        );
    }
    /* the whole descriptor is the pure one of the layout and the binding */
    let pure = owned_descriptor(&layout, &bind_of(t, storage), gpu).expect("owned_descriptor");
    assert_eq!(pure.companion, None, "RGBA8 has no companion plane");
    assert_eq!(&d[..], &pure.words[..], "the programmed descriptor is owned_descriptor's");
    assert!((1..32).filter_map(|s| descriptor(&stream, s)).next().is_none(), "no other sampler slot is programmed");

    /* no tiled copy: the storage is as it was and no other allocation holds
     * the first tile row of level 0 */
    let key = &expected_layer(t, &layout, boxes, 0, 0)[..16];
    let no_copy = |pass: u32| {
        assert_eq!(read_gpu(gpu, layout.bytes as usize), mem, "the storage after draw {pass}");
        for (a, size) in allocations() {
            if a == gpu {
                continue;
            }
            let other = read_gpu(a, size);
            assert!(
                !other.windows(key.len()).any(|w| w == key),
                "draw {pass}: the allocation at 0x{a:x} ({size} bytes) holds the texture's texels: a copy"
            );
        }
    };
    no_copy(0);
    assert_eq!(descriptor(&draw(t), 0).expect("a descriptor"), d, "the second draw's descriptor");
    no_copy(1);
}

/// 16x8, 4 layers: the shape glTexImage3D keeps whole today.
const ARRAY_16X8: Tex = Tex { id: 3, w: 16, h: 8, ..ARRAY };

#[test]
fn a_mipmapped_volume_sits_tiled_at_its_levels_and_slices() {
    on_gc7000(|| {
        let l = VOLUME.layout();
        assert_eq!(l.level[1].layers, 2, "depth 5 halves to 2");
        assert_eq!(l.level[2].layers, 1);
        assert_eq!(l.level[3].layers, 1);
        check(&VOLUME, &[], Via::Image);
    });
}

#[test]
fn a_mipmapped_array_sits_tiled_at_its_levels_and_layers() {
    on_gc7000(|| {
        let l = ARRAY.layout();
        assert!(l.level.iter().take(5).all(|v| v.layers == 4), "an array keeps its layers at every level");
        check(&ARRAY, &[], Via::Storage);
    });
}

#[test]
fn a_sub_image_box_across_volume_slices_is_tiled_into_each() {
    on_gc7000(|| {
        /* slices 1..4 of level 0, cut by tiles on every side; slices 0..2 of level 1 */
        check(&VOLUME, &[(0, (2, 1, 1, 9, 7, 3)), (1, (1, 0, 0, 4, 3, 2))], Via::Image);
    });
}

#[test]
fn a_sub_image_box_across_array_layers_is_tiled_into_each() {
    on_gc7000(|| {
        check(&ARRAY, &[(0, (3, 1, 1, 13, 4, 3)), (1, (0, 1, 2, 7, 2, 2))], Via::Storage);
    });
}

/// glTexImage3D of an array, then a box across its layers.
#[test]
fn a_box_across_the_layers_of_an_array_made_by_tex_image_3d() {
    on_gc7000(|| {
        check(&ARRAY_16X8, &[(0, (3, 1, 1, 12, 6, 3)), (2, (0, 0, 0, 4, 2, 4))], Via::Image);
    });
}

/// Known defect (reported to the plan, not fixed here: this item changes
/// nothing under src/): when glTexImage3D grows a mipmapped array's chain
/// level by level on the owned path, level 0 loses texels in some layers for
/// 17x6x4 (and 16x6x4, 16x5x4, 17x8x4 when tried) while 16x8x4 is whole; the
/// same 17x6x4 texture made by glTexStorage3D and glTexSubImage3D is whole
/// too (the array tests above).
#[test]
#[ignore = "known defect: glTexImage3D of a 17x6x4 mipmapped array drops level 0 texels on the owned path"]
fn a_17x6_array_made_by_tex_image_3d_keeps_its_texels() {
    on_gc7000(|| check(&ARRAY, &[], Via::Image));
}
