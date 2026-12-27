// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): an owned 2D array texture (one TILED
//! resource the back end owns, issue #24, docs/notes/gc-tiled-storage.md)
//! keeps every texel of every level and layer, whatever its size.
//!
//! With `vivante::owned::set_enabled(true)` this file makes a mipmapped 2D
//! array of every width and height of {1, 2, 3, 4, 5, 7, 8, 9, 13, 16, 17,
//! 31, 33, 64, 65} by every layer count of {1, 2, 3, 5, 6}, in RGBA8, RG8,
//! R8, RGBA16F and RGBA32F, with its full chain specified
//!
//! - by one glTexImage3D per level, level 0 first (the GL core lays a
//!   non-power-of-two texture out again as its chain grows, keeping the
//!   levels it holds through the texel hooks);
//! - by glTexStorage3D and one glTexSubImage3D of each whole level.
//!
//! Each texel is named by (level, layer, x, y). Every level and layer is
//! then read back through the GL core's read path: glReadPixels of a
//! framebuffer whose colour attachment is that level and layer
//! (glFramebufferTextureLayer), which untiles through the `read_texels`
//! hook. RGBA32F is not colour-renderable here (ES 3.0 without
//! GL_EXT_color_buffer_float), so its framebuffer is incomplete and it is
//! read with `read_texels` itself, from the storage the texture holds.
//! Every texture of the table is owned (asserted). A test collects every
//! case that differs and fails with the list, so a failing run names the
//! sizes. With the owned branch of the GL core's re-layout turned off (the
//! kept levels copied as a linear chain) most non-power-of-two sizes of
//! the glTexImage3D arm fail.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_array_sizes
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect, GLES_TEXTYPE_2D_ARRAY};
use yakogl::backend::{GLES_TEXFMT_R8, GLES_TEXFMT_RG8, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_upload.rs, but its --
 * addresses are reused once freed) ------------------------------------ */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    fence: i64,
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
        /* first fit over the live allocations, in pages: this file frees
         * thousands of textures, and addresses that only counted up would
         * run from one heap into the next */
        let pages = |n: usize| (n as u64).div_ceil(4096) * 4096;
        let mut gpu = heap_base + 0x1000;
        for (g, a) in p.allocs.range(gpu..) {
            if *g >= gpu + pages(size) {
                break;
            }
            gpu = gpu.max(g + pages(a.size));
        }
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

/// Run `case` with the Vivante back end up on the stand-in OSAL, its owned
/// storage on, and a fresh 64x64 context; owned storage is off again after.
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
        /* leaked, not freed, as in gc_npot_repeat.rs */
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

fn gl_error() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/* ---- the table ---------------------------------------------------------- */

const SIZES: [u32; 15] = [1, 2, 3, 4, 5, 7, 8, 9, 13, 16, 17, 31, 33, 64, 65];
const LAYERS: [u32; 5] = [1, 2, 3, 5, 6];

/// One format of the table.
#[derive(Clone, Copy)]
struct Fmt {
    name: &'static str,
    internal: GLenum,
    format: GLenum,
    data_type: GLenum,
    texfmt: u8,
    /// Channels a texel holds.
    channels: usize,
    /// Bytes of one channel.
    chan_bytes: usize,
    /// Colour-renderable, so glReadPixels of a framebuffer reads it; an
    /// RGBA32F texture is not (ES 3.0 without GL_EXT_color_buffer_float,
    /// which the GC7000 does not draw), and is read through `read_texels`,
    /// the hook glReadPixels reads an owned texture with.
    renderable: bool,
}

const RGBA8: Fmt = Fmt {
    name: "RGBA8",
    internal: GL_RGBA8,
    format: GL_RGBA,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RGBA8,
    channels: 4,
    chan_bytes: 1,
    renderable: true,
};
const RG8: Fmt = Fmt {
    name: "RG8",
    internal: GL_RG8,
    format: GL_RG,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RG8,
    channels: 2,
    chan_bytes: 1,
    renderable: true,
};
const R8: Fmt = Fmt {
    name: "R8",
    internal: GL_R8,
    format: GL_RED,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_R8,
    channels: 1,
    chan_bytes: 1,
    renderable: true,
};
const RGBA16F: Fmt = Fmt {
    name: "RGBA16F",
    internal: GL_RGBA16F,
    format: GL_RGBA,
    data_type: GL_HALF_FLOAT,
    texfmt: GLES_TEXFMT_RGBA16F,
    channels: 4,
    chan_bytes: 2,
    renderable: true,
};
const RGBA32F: Fmt = Fmt {
    name: "RGBA32F",
    internal: GL_RGBA32F,
    format: GL_RGBA,
    data_type: GL_FLOAT,
    texfmt: GLES_TEXFMT_RGBA32F,
    channels: 4,
    chan_bytes: 4,
    renderable: false,
};

/// How the levels are specified.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Via {
    /// One glTexImage3D per level, level 0 first.
    ImagePerLevel,
    /// glTexStorage3D of the chain, then one glTexSubImage3D per level.
    StorageSub,
}

/// A small mix of (level, layer, x, y): what an 8-bit channel holds.
fn mix(l: u32, z: u32, x: u32, y: u32) -> u32 {
    let mut h = (l << 24) ^ (z << 16) ^ (y << 8) ^ x;
    h = h.wrapping_mul(0x9e37_79b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca77);
    h ^ (h >> 13)
}

/// The channel values of texel (x, y) of layer `z` of level `l`, as the
/// numbers glReadPixels returns them: bytes for the 8-bit formats, floats
/// for the others. An RGBA8 or float texel names all four of (l, z, x, y)
/// exactly; an R8 or RG8 texel holds a hash of them.
fn values(f: &Fmt, l: u32, z: u32, x: u32, y: u32) -> [f32; 4] {
    match (f.chan_bytes, f.channels) {
        (1, 4) => [x as f32, y as f32, ((z << 4) | l) as f32, 0xa5 as f32],
        (1, n) => {
            let h = mix(l, z, x, y).to_le_bytes();
            let mut v = [0.0, 0.0, 0.0, 255.0];
            for (c, b) in v.iter_mut().zip(h).take(n) {
                *c = f32::from(b);
            }
            v
        }
        /* halves of 1 + n/1024, exact in a half and a float */
        (2, _) => [x, y, z * 16 + l, 0x155].map(|n| 1.0 + n as f32 / 1024.0),
        _ => [x as f32, y as f32, (z * 16 + l) as f32, 1000.0 + (x ^ y) as f32],
    }
}

/// The bytes of one texel as GL takes it in `f.format` / `f.data_type`.
fn texel_bytes(f: &Fmt, l: u32, z: u32, x: u32, y: u32) -> Vec<u8> {
    let v = values(f, l, z, x, y);
    v[..f.channels]
        .iter()
        .flat_map(|c| match f.chan_bytes {
            1 => vec![*c as u8],
            2 => ((0x3c00 + ((c - 1.0) * 1024.0).round() as u32) as u16).to_le_bytes().to_vec(),
            _ => c.to_le_bytes().to_vec(),
        })
        .collect()
}

/// Level `l` of a `layers`-layer array of `w x h`, rows back to back.
fn level_image(f: &Fmt, l: u32, w: u32, h: u32, layers: u32) -> Vec<u8> {
    let mut v = Vec::new();
    for z in 0..layers {
        for y in 0..h {
            for x in 0..w {
                v.extend(texel_bytes(f, l, z, x, y));
            }
        }
    }
    v
}

fn levels_of(w: u32, h: u32) -> u32 {
    32 - w.max(h).leading_zeros()
}

fn level_size(w: u32, h: u32, l: u32) -> (u32, u32) {
    ((w >> l).max(1), (h >> l).max(1))
}

/// Make the array, upload its chain `via` and read every level and layer
/// back. `Err` names the first thing that differs.
fn one(f: &Fmt, via: Via, w: u32, h: u32, layers: u32, fb: GLuint) -> Result<(), String> {
    let levels = levels_of(w, h);
    assert!(
        owned::layout_of(GLES_TEXTYPE_2D_ARRAY, f.texfmt, w, h, layers, levels as u8).is_some(),
        "{} {w}x{h}x{layers}: not an owned texture",
        f.name
    );
    let mut name: GLuint = 0;
    let mut result = Ok(());
    // SAFETY: plain GL calls; each image holds its level's texels.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D_ARRAY, name);
        if via == Via::StorageSub {
            glTexStorage3D(
                GL_TEXTURE_2D_ARRAY,
                levels as GLsizei,
                f.internal,
                w as GLsizei,
                h as GLsizei,
                layers as GLsizei,
            );
            let e = gl_error();
            if e != GL_NO_ERROR {
                result = Err(format!("glTexStorage3D: GL error 0x{e:x}"));
            }
        }
        for l in 0..levels {
            if result.is_err() {
                break;
            }
            let (lw, lh) = level_size(w, h, l);
            let img = level_image(f, l, lw, lh, layers);
            let (wi, hi, di) = (lw as GLsizei, lh as GLsizei, layers as GLsizei);
            match via {
                Via::ImagePerLevel => glTexImage3D(
                    GL_TEXTURE_2D_ARRAY,
                    l as GLint,
                    f.internal as GLint,
                    wi,
                    hi,
                    di,
                    0,
                    f.format,
                    f.data_type,
                    img.as_ptr().cast(),
                ),
                Via::StorageSub => glTexSubImage3D(
                    GL_TEXTURE_2D_ARRAY,
                    l as GLint,
                    0,
                    0,
                    0,
                    wi,
                    hi,
                    di,
                    f.format,
                    f.data_type,
                    img.as_ptr().cast(),
                ),
            }
            let e = gl_error();
            if e != GL_NO_ERROR {
                result = Err(format!("upload of level {l}: GL error 0x{e:x}"));
            }
        }
        if result.is_ok() {
            result = if f.renderable {
                read_all(f, name, w, h, layers, levels, fb)
            } else {
                read_hook(f, w, h, layers, levels)
            };
        }
        /* detached while its framebuffer is bound, so the name is free again */
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, 0, 0, 0);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteTextures(1, &name);
        let e = gl_error();
        assert_eq!(e, GL_NO_ERROR, "glDeleteTextures: 0x{e:x}");
    }
    result
}

/// Read every level and layer of texture `name` through `fb` and compare.
fn read_all(f: &Fmt, name: GLuint, w: u32, h: u32, layers: u32, levels: u32, fb: GLuint) -> Result<(), String> {
    let float = f.chan_bytes > 1;
    for l in 0..levels {
        let (lw, lh) = level_size(w, h, l);
        for z in 0..layers {
            let n = (lw * lh * 4) as usize;
            let mut bytes = vec![0xeeu8; n * if float { 4 } else { 1 }];
            // SAFETY: plain GL calls; `bytes` holds lh rows of lw RGBA pixels, PACK_ALIGNMENT 1.
            let (status, e) = unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, l as GLint, z as GLint);
                let status = glCheckFramebufferStatus(GL_FRAMEBUFFER);
                if status == GL_FRAMEBUFFER_COMPLETE {
                    let ty = if float { GL_FLOAT } else { GL_UNSIGNED_BYTE };
                    glReadPixels(0, 0, lw as GLsizei, lh as GLsizei, GL_RGBA, ty, bytes.as_mut_ptr().cast());
                }
                (status, gl_error())
            };
            if status != GL_FRAMEBUFFER_COMPLETE {
                return Err(format!("level {l} layer {z}: framebuffer status 0x{status:x}"));
            }
            if e != GL_NO_ERROR {
                return Err(format!("level {l} layer {z}: glReadPixels GL error 0x{e:x}"));
            }
            let got: Vec<f32> = if float {
                bytes.as_chunks::<4>().0.iter().map(|c| f32::from_ne_bytes(*c)).collect()
            } else {
                bytes.iter().map(|b| f32::from(*b)).collect()
            };
            for y in 0..lh {
                for x in 0..lw {
                    /* an R8 or RG8 texel reads back as (r, g or 0, 0, 255),
                     * as `values` gives it; the float formats here are RGBA */
                    let want = values(f, l, z, x, y);
                    let at = ((y * lw + x) * 4) as usize;
                    let px = &got[at..at + 4];
                    if px != want {
                        return Err(format!(
                            "level {l} ({lw}x{lh}) layer {z} texel ({x},{y}): got {px:?}, want {want:?}"
                        ));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Read every level and layer of the one live 2D array through the
/// `read_texels` hook, from the storage the GL core holds for it now, and
/// compare with the texels uploaded (in the upload's own bytes).
fn read_hook(f: &Fmt, w: u32, h: u32, layers: u32, levels: u32) -> Result<(), String> {
    let c = yakogl::gl::context::current().expect("a current context");
    let mut live = c.objs_ref().textures.iter().filter(|x| x.used && x.target == GL_TEXTURE_2D_ARRAY);
    let tex = live.next().expect("the texture");
    assert!(live.next().is_none(), "one 2D array alive");
    if u32::from(tex.chain_levels) != levels {
        return Err(format!("the chain holds {} levels, not {levels}", tex.chain_levels));
    }
    let mem = tex.mem;
    let b = GlesTextureBind {
        format: f.texfmt,
        type_: GLES_TEXTYPE_2D_ARRAY,
        layers: layers as u16,
        base_gpu: mem.gpu,
        cpu: mem.cpu as *const c_void,
        width: w,
        height: h,
        bytes: mem.size as u32,
        mip_levels: levels as u8,
        owned: 1,
        ..GlesTextureBind::ZERO
    };
    let bpp = (f.channels * f.chan_bytes) as u32;
    for l in 0..levels {
        let (lw, lh) = level_size(w, h, l);
        for z in 0..layers {
            let pitch = lw * bpp;
            let mut got = vec![0xeeu8; (pitch * lh) as usize];
            let r = TexelRect { level: l as u8, layer: z, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
            // SAFETY: `got` holds lh rows of lw texels; `b` names the live storage.
            unsafe { read_texels(&b, &r, got.as_mut_ptr(), pitch) };
            let want: Vec<u8> = (0..lh).flat_map(|y| (0..lw).flat_map(move |x| texel_bytes(f, l, z, x, y))).collect();
            if let Some(i) = (0..got.len()).find(|i| got[*i] != want[*i]) {
                let t = i as u32 / bpp;
                return Err(format!(
                    "level {l} ({lw}x{lh}) layer {z} texel ({},{}): got {:02x?}, want {:02x?}",
                    t % lw,
                    t / lw,
                    &got[(t * bpp) as usize..((t + 1) * bpp) as usize],
                    &want[(t * bpp) as usize..((t + 1) * bpp) as usize]
                ));
            }
        }
    }
    Ok(())
}

/// The whole size table of `f` specified `via`: every failing case named.
fn table(f: Fmt, via: Via) {
    on_gc7000(|| {
        let mut fb: GLuint = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glPixelStorei(GL_PACK_ALIGNMENT, 1);
            glActiveTexture(GL_TEXTURE0);
            glGenFramebuffers(1, &mut fb);
        }
        assert_eq!(gl_error(), GL_NO_ERROR, "set-up");
        let mut failed = Vec::new();
        let mut cases = 0usize;
        for &w in &SIZES {
            for &h in &SIZES {
                for &layers in &LAYERS {
                    cases += 1;
                    if let Err(e) = one(&f, via, w, h, layers, fb) {
                        failed.push(format!("{w}x{h}x{layers}: {e}"));
                    }
                }
            }
        }
        // SAFETY: plain GL call.
        unsafe { glDeleteFramebuffers(1, &fb) };
        assert!(
            failed.is_empty(),
            "{} 2D arrays, {via:?}: {} of {cases} sizes lose texels:\n{}",
            f.name,
            failed.len(),
            failed.join("\n")
        );
    });
}

#[test]
fn rgba8_arrays_by_teximage3d_per_level_keep_every_texel() {
    table(RGBA8, Via::ImagePerLevel);
}

#[test]
fn rgba8_arrays_by_texstorage3d_keep_every_texel() {
    table(RGBA8, Via::StorageSub);
}

#[test]
fn rg8_arrays_by_teximage3d_per_level_keep_every_texel() {
    table(RG8, Via::ImagePerLevel);
}

#[test]
fn rg8_arrays_by_texstorage3d_keep_every_texel() {
    table(RG8, Via::StorageSub);
}

#[test]
fn r8_arrays_by_teximage3d_per_level_keep_every_texel() {
    table(R8, Via::ImagePerLevel);
}

#[test]
fn r8_arrays_by_texstorage3d_keep_every_texel() {
    table(R8, Via::StorageSub);
}

#[test]
fn rgba16f_arrays_by_teximage3d_per_level_keep_every_texel() {
    table(RGBA16F, Via::ImagePerLevel);
}

#[test]
fn rgba16f_arrays_by_texstorage3d_keep_every_texel() {
    table(RGBA16F, Via::StorageSub);
}

#[test]
fn rgba32f_arrays_by_teximage3d_per_level_keep_every_texel() {
    table(RGBA32F, Via::ImagePerLevel);
}

#[test]
fn rgba32f_arrays_by_texstorage3d_keep_every_texel() {
    table(RGBA32F, Via::StorageSub);
}
