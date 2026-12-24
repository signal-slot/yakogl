// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): textures of 64-bit and 128-bit texels
//! are one TILED resource each in the owned path, with no tiled twin (issue
//! #24, docs/notes/gc-tiled-storage.md; the sampling side is
//! docs/notes/gc-128bit-texture-sampling.md).
//!
//! With `vivante::owned::set_enabled(true)` an RGBA16F texture (8-byte
//! texels, one plane) and an RGBA32F or RGBA32UI one (16-byte texels, two
//! G32R32 planes a level, the second half way into the level) of 13x9 texels
//! and 3 levels (13x9, 6x4, 3x2: no level a multiple of 4) is laid out as
//! `vivante::owned::layout_of` says. For each of the three this file checks
//! that
//!
//! - the texels of glTexStorage2D with a glTexSubImage2D a level (3 levels), and of
//!   glTexImage2D (a one-level texture), land in the GPU pool where the layout puts
//!   them, tiled 4x4 (a 16-byte texel's halves in the two planes), and the
//!   padding is zero; the expected bytes are tiled here from the source
//!   texels, not by `owned::write_rect`;
//! - a glTexSubImage2D rectangle, cut by tiles on every side, changes only
//!   its own texels, at level 0 and at level 1;
//! - a draw that samples the texture writes a descriptor whose plane-0 words
//!   hold the layout's level addresses, and, for 16-byte texels, a companion
//!   whose words hold each level's second plane (`second_plane_offset`);
//! - no tiled copy was made: `tiled_copy::lookup` has none, the storage is
//!   unchanged by the draws, and no other allocation holds the texels.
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
use yakogl::backend::{
    GlesTextureBind, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA32UI, GLES_TEXTYPE_2D,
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

/// One texture: what GL is told and what the storage holds.
#[derive(Clone, Copy)]
struct Tex {
    /// Tells the textures of this file apart in their texels.
    id: u32,
    internal: GLenum,
    format: GLenum,
    data_type: GLenum,
    texfmt: u8,
    bpp: u32,
    sampler: &'static str,
    out: &'static str,
    /// Levels of the texture.
    levels: u8,
    /// Specified by glTexStorage2D and a glTexSubImage2D a level; else by
    /// glTexImage2D (see `upload`).
    storage: bool,
}

const W: u32 = 13;
const H: u32 = 9;

const RGBA16F: Tex = Tex {
    id: 1,
    internal: GL_RGBA16F,
    format: GL_RGBA,
    data_type: GL_HALF_FLOAT,
    texfmt: GLES_TEXFMT_RGBA16F,
    bpp: 8,
    sampler: "sampler2D",
    out: "vec4",
    levels: 3,
    storage: true,
};

const RGBA32F: Tex = Tex {
    id: 2,
    internal: GL_RGBA32F,
    format: GL_RGBA,
    data_type: GL_FLOAT,
    texfmt: GLES_TEXFMT_RGBA32F,
    bpp: 16,
    sampler: "sampler2D",
    out: "vec4",
    levels: 3,
    storage: true,
};

const RGBA32UI: Tex = Tex {
    id: 3,
    internal: GL_RGBA32UI,
    format: GL_RGBA_INTEGER,
    data_type: GL_UNSIGNED_INT,
    texfmt: GLES_TEXFMT_RGBA32UI,
    bpp: 16,
    sampler: "usampler2D",
    out: "uvec4",
    levels: 3,
    storage: true,
};

impl Tex {
    fn layout(&self) -> Layout {
        let l = owned::layout_of(GLES_TEXTYPE_2D, self.texfmt, W, H, 1, self.levels).expect("an owned layout");
        /* the same as the geometry formula, so a wrong texfmt shows */
        let l2 = owned::owned_layout(Kind::Tex2D, self.bpp, W, H, 1, self.levels, owned::PAD_X).expect("a layout");
        assert_eq!((l.bytes, l.align), (l2.bytes, l2.align), "layout_of and owned_layout agree");
        l
    }
}

fn level_size(l: u32) -> (u32, u32) {
    ((W >> l).max(1), (H >> l).max(1))
}

/// The bytes of texel (x, y) of level `l` of `t` in upload `salt`: they name
/// all of those, so a texel in the wrong place or from another upload is
/// seen. Finite floats and halves, which no conversion touches; never all
/// zero, so a texel is told from the padding.
fn texel(t: &Tex, salt: u32, l: u32, x: u32, y: u32) -> Vec<u8> {
    let tag = t.id * 64 + salt * 32 + l * 8;
    match t.bpp {
        8 => [tag, x, y, 0x2a].iter().flat_map(|v| ((0x3c00 + v) as u16).to_le_bytes()).collect(),
        _ if t.data_type == GL_FLOAT => [tag, x, y, 42].iter().flat_map(|v| (1.0 + *v as f32).to_le_bytes()).collect(),
        _ => [tag, x, y, 0xdead_0000].iter().flat_map(|v| v.to_le_bytes()).collect(),
    }
}

/// The rectangle (`x`, `y`, `w`, `h`) of level `l` as GL takes it: rows of
/// `w` texels, back to back (GL_UNPACK_ALIGNMENT 1).
fn image(t: &Tex, salt: u32, l: u32, (x, y, w, h): (u32, u32, u32, u32)) -> Vec<u8> {
    (0..h).flat_map(|j| (0..w).flat_map(move |i| texel(t, salt, l, x + i, y + j))).collect()
}

/// Byte offset of texel (x, y) in a `tw`-wide 4x4-tiled layer of `bpp`-byte
/// texels: tiles row-major, a tile's texels row-major.
fn tiled_at(x: u32, y: u32, tw: u32, bpp: u32) -> usize {
    ((((y / 4) * (tw / 4) + x / 4) * 16 + (y % 4) * 4 + x % 4) * bpp) as usize
}

/// What the storage of `t` holds once every level was uploaded with the salt
/// `salt_of(level, x, y)` gives: each texel tiled at the layout's offset, a
/// 16-byte texel's halves in the level's two planes, zero in every padding
/// byte.
fn expected(t: &Tex, salt_of: impl Fn(u32, u32, u32) -> u32) -> Vec<u8> {
    let layout = t.layout();
    let mut out = vec![0u8; layout.bytes as usize];
    for l in 0..u32::from(t.levels) {
        let lv = &layout.level[l as usize];
        let (lw, lh) = level_size(l);
        assert_eq!((lv.width, lv.height, lv.layers), (lw, lh, 1), "level {l} of the layout");
        assert_eq!(lv.padded_width % 4, 0, "level {l}'s row is whole tiles");
        let at = lv.off as usize;
        for y in 0..lh {
            for x in 0..lw {
                let px = texel(t, salt_of(l, x, y), l, x, y);
                if t.bpp == 16 {
                    /* plane 0 holds the first 8 bytes, plane 1 the rest, a
                     * level's second plane half way into its two */
                    let p1 = layout.second_plane_offset(l as u8).expect("a second plane") as usize;
                    let o = at + tiled_at(x, y, lv.padded_width, 8);
                    out[o..o + 8].copy_from_slice(&px[..8]);
                    out[o + p1..o + p1 + 8].copy_from_slice(&px[8..]);
                } else {
                    assert!(layout.second_plane_offset(l as u8).is_none(), "a one-plane level");
                    let o = at + tiled_at(x, y, lv.padded_width, t.bpp);
                    out[o..o + px.len()].copy_from_slice(&px);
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

fn sub_image(t: &Tex, salt: u32, l: u32, rect: (u32, u32, u32, u32)) {
    let (x, y, w, h) = rect;
    let img = image(t, salt, l, rect);
    // SAFETY: plain GL call; `img` holds the rectangle's texels.
    unsafe {
        glTexSubImage2D(
            GL_TEXTURE_2D,
            l as GLint,
            x as GLint,
            y as GLint,
            w as GLsizei,
            h as GLsizei,
            t.format,
            t.data_type,
            img.as_ptr().cast(),
        )
    };
    no_error(&format!("sub-image of level {l}"));
}

/// Make `t` on unit 0 and upload its three levels by glTexImage2D. Returns
/// the storage the uploads allocated: its GPU address and size.
fn upload(t: &Tex) -> (u64, usize) {
    let before = allocations();
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let mut name: GLuint = 0;
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, name);
        if t.storage {
            glTexStorage2D(GL_TEXTURE_2D, GLsizei::from(t.levels), t.internal, W as GLsizei, H as GLsizei);
            no_error("glTexStorage2D");
        }
        for l in 0..u32::from(t.levels) {
            let (lw, lh) = level_size(l);
            if t.storage {
                sub_image(t, 0, l, (0, 0, lw, lh));
                continue;
            }
            let img = image(t, 0, l, (0, 0, lw, lh));
            glTexImage2D(
                GL_TEXTURE_2D,
                l as GLint,
                t.internal as GLint,
                lw as GLsizei,
                lh as GLsizei,
                0,
                t.format,
                t.data_type,
                img.as_ptr().cast(),
            );
            no_error(&format!("upload of level {l}"));
        }
        let mip = if t.levels > 1 { GL_NEAREST_MIPMAP_NEAREST } else { GL_NEAREST };
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, mip as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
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
        type_: GLES_TEXTYPE_2D,
        layers: 1,
        base_gpu: gpu,
        cpu,
        width: W,
        height: H,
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
        "#version 300 es\nprecision highp float;\nprecision highp int;\nuniform highp {} s;\nout {} o;\nvoid main() {{ o = texture(s, vec2(0.3, 0.5)); }}\n",
        t.sampler, t.out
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

/// The words of slot `slot`'s descriptor in the last kick, if it wrote one.
fn descriptor(stream: &[(u32, u32)], slot: u32) -> Option<Vec<u32>> {
    let a = stream.iter().rev().find(|(r, _)| *r == nte_descriptor_addr(slot))?.1;
    (a != 0).then(|| words_at(u64::from(a), GC_TEXDESC_BYTES / 4))
}

/// The whole case of one texture: upload, storage, sub-images, draw.
fn check(t: &Tex) {
    let layout = t.layout();
    assert_eq!(layout.plane_bpp(), if t.bpp == 16 { 8 } else { t.bpp }, "plane_bpp");
    assert_eq!(layout.second_plane_offset(0).is_some(), t.bpp == 16, "a second plane exactly for 16-byte texels");
    let storage = upload(t);
    let (gpu, _) = storage;
    assert_eq!(gpu % u64::from(layout.align), 0, "the storage starts on the layout's alignment");
    assert_eq!(read_gpu(gpu, layout.bytes as usize), expected(t, |_, _, _| 0), "the storage after the uploads");

    /* sub-images cut by tiles on every side: inside level 0, and the
     * right-hand columns of level 1 */
    let (w1, h1) = level_size(1);
    let mut subs = vec![(0u32, (1u32, 2u32, W - 3, H - 3))];
    if t.levels > 1 {
        subs.push((1, (w1 - 3, 1, 3, h1 - 2)));
    }
    for (l, rect) in &subs {
        sub_image(t, 1, *l, *rect);
    }
    let salt_of = |l: u32, x: u32, y: u32| {
        let inside = |&(sl, (rx, ry, rw, rh)): &(u32, (u32, u32, u32, u32))| {
            sl == l && x >= rx && x < rx + rw && y >= ry && y < ry + rh
        };
        u32::from(subs.iter().any(inside))
    };
    let want = expected(t, salt_of);
    assert_eq!(read_gpu(gpu, layout.bytes as usize), want, "the storage after the sub-images");

    /* the draw: plane 0's descriptor, in the storage */
    let b = bind_of(t, storage);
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
    assert_eq!(word(&d, GC_TEXDESC_SIZE), texdesc_size_width(W) | texdesc_size_height(H), "SIZE");
    for l in 0..u32::from(t.levels) {
        assert_eq!(
            u64::from(word(&d, texdesc_lod_addr(l))),
            gpu + u64::from(layout.level[l as usize].off),
            "plane 0, level {l}: in the storage, at the layout's offset"
        );
    }
    /* plane 1: a companion slot with the same words, each at the level's second plane */
    let others: Vec<Vec<u32>> = (1..32).filter_map(|s| descriptor(&stream, s)).collect();
    if t.bpp == 16 {
        assert_eq!(others.len(), 1, "one companion slot");
        for l in 0..u32::from(t.levels) {
            let p1 = layout.second_plane_offset(l as u8).expect("a second plane");
            assert_eq!(
                u64::from(word(&others[0], texdesc_lod_addr(l))),
                gpu + u64::from(layout.level[l as usize].off + p1),
                "plane 1, level {l}: the second plane"
            );
        }
        assert_eq!(word(&others[0], GC_TEXDESC_CONFIG0), word(&d, GC_TEXDESC_CONFIG0), "the companion's CONFIG0");
        assert_eq!(word(&others[0], GC_TEXDESC_LINEAR_STRIDE), l0.pitch, "the companion's LINEAR_STRIDE");
    } else {
        assert!(others.is_empty(), "no other sampler slot is programmed");
    }

    /* no tiled copy: the cache has none, the storage is as it was, and no
     * other allocation holds the first tile row of its level 0 (4 texels of
     * one plane, which a copy at either padding starts with) */
    let key = &want[..(4 * layout.plane_bpp()) as usize];
    let no_copy = |pass: u32| {
        assert!(yakogl::vivante::tiled_copy::lookup(&b, 0).is_none(), "draw {pass}: a tiled copy exists");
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
    let again = descriptor(&draw(t), 0).expect("a descriptor in slot 0");
    assert_eq!(again, d, "the second draw's descriptor");
    no_copy(1);
}

/// The same texture specified by glTexImage2D, which is one level: a second
/// level of a non-power-of-two texture re-lays the chain out and moves the
/// first level's bytes as linear rows (see the report of this item).
const fn by_teximage(t: Tex) -> Tex {
    Tex { levels: 1, storage: false, ..t }
}

#[test]
fn an_rgba16f_texture_is_uploaded_tiled_in_one_plane() {
    on_gc7000(|| check(&RGBA16F));
}

#[test]
fn an_rgba32f_texture_is_uploaded_tiled_in_two_planes() {
    on_gc7000(|| check(&RGBA32F));
}

#[test]
fn an_rgba32ui_texture_is_uploaded_tiled_in_two_planes() {
    on_gc7000(|| check(&RGBA32UI));
}

#[test]
fn glteximage2d_of_an_rgba16f_texture_lands_tiled() {
    on_gc7000(|| check(&by_teximage(RGBA16F)));
}

#[test]
fn glteximage2d_of_an_rgba32f_texture_lands_tiled_in_two_planes() {
    on_gc7000(|| check(&by_teximage(RGBA32F)));
}

#[test]
fn glteximage2d_of_an_rgba32ui_texture_lands_tiled_in_two_planes() {
    on_gc7000(|| check(&by_teximage(RGBA32UI)));
}
