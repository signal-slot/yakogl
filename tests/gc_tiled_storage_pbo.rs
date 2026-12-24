// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): pixel buffer objects against a texture
//! whose storage the back end owns (issue #24, docs/notes/gc-tiled-storage.md).
//!
//! With `vivante::owned::set_enabled(true)` the texels of an owned cube, 2D
//! array, 3D or 128-bit texture live in one 4x4-tiled resource. This file
//! drives the two buffer paths the GL core has to bring to that resource:
//!
//! - uploads from a bound GL_PIXEL_UNPACK_BUFFER at a non-zero offset
//!   (glTexImage2D and glTexSubImage2D of a cube face, glTexSubImage3D of a
//!   2D array layer and of a 3D slice under ROW_LENGTH, IMAGE_HEIGHT and
//!   SKIP_*, an RGBA32F texture);
//! - glReadPixels of an owned cube face or array layer into a bound
//!   GL_PIXEL_PACK_BUFFER, mapped with glMapBufferRange.
//!
//! Every texel of every level and layer is read back through `read_texels`
//! and compared with the texels the test sent; the readbacks compare every
//! byte of the mapped buffer, the bytes around the rectangle included.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_pbo
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{
    read_texels, GlesTextureBind, TexelRect, GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8,
    GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE,
};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind, Layout};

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

/// GPU addresses of the stand-in's live allocations, with their sizes.
fn allocations() -> Vec<(u64, usize)> {
    with_platform(|p| p.allocs.iter().map(|(g, a)| (*g, a.size)).collect())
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

/// A second RGBA8 array, for the readbacks (an RGBA16F layer would be read as floats).
const ARRAY8: Tex = Tex {
    id: 7,
    target: GL_TEXTURE_2D_ARRAY,
    kind: Kind::Array2D,
    type_: GLES_TEXTYPE_2D_ARRAY,
    internal: GL_RGBA8,
    format: GL_RGBA,
    data_type: GL_UNSIGNED_BYTE,
    texfmt: GLES_TEXFMT_RGBA8,
    bpp: 4,
    w: 8,
    h: 8,
    layers: 3,
    levels: 3,
};

/* ---- buffers ------------------------------------------------------------ */

/// A buffer bound to `target` holding `data`.
fn buffer(target: GLenum, data: &[u8]) -> GLuint {
    let mut b: GLuint = 0;
    // SAFETY: plain GL calls; `data` is live for the call.
    unsafe {
        glGenBuffers(1, &mut b);
        glBindBuffer(target, b);
        glBufferData(target, data.len() as GLsizeiptr, data.as_ptr().cast(), GL_STATIC_DRAW);
    }
    no_error("glBufferData");
    b
}

/// The offset a glTex*Image call takes a PBO's pixels from.
fn at(off: usize) -> *const c_void {
    off as *const c_void
}

/// Make `t` on unit 0 with every level and layer uploaded from one unpack
/// buffer, each image at its own non-zero offset (the images after a 3-byte
/// pad and then 5 bytes apart), salt 0. Returns the name and the storage.
fn upload_from_pbo(t: &Tex) -> (GLuint, (u64, usize)) {
    let before = allocations();
    let mut data: Vec<u8> = vec![0x77; 4];
    let mut offs = Vec::new();
    for l in 0..u32::from(t.levels) {
        let (lw, lh) = level_size(t, l);
        for layer in 0..level_layers(t, l) {
            offs.push(data.len());
            data.extend(image(t, 0, l, layer, (0, 0, lw, lh)));
            data.extend([0x77; 4]);
        }
    }
    let internal = t.internal as GLint;
    let mut name: GLuint = 0;
    let mut n = 0;
    // SAFETY: plain GL calls; the offsets lie inside the bound buffer.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
        buffer(GL_PIXEL_UNPACK_BUFFER, &data);
        for l in 0..u32::from(t.levels) {
            let (lw, lh) = level_size(t, l);
            let (wi, hi, li) = (lw as GLsizei, lh as GLsizei, l as GLint);
            match t.kind {
                Kind::Tex2D => {
                    glTexImage2D(t.target, li, internal, wi, hi, 0, t.format, t.data_type, at(offs[n]));
                    n += 1;
                }
                Kind::Cube => {
                    for face in 0..6 {
                        let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                        glTexImage2D(target, li, internal, wi, hi, 0, t.format, t.data_type, at(offs[n]));
                        n += 1;
                    }
                }
                Kind::Array2D | Kind::Tex3D => {
                    /* one call: the layers are back to back in the source,
                     * so the pad between images is not used here */
                    let depth = level_layers(t, l);
                    let tight: Vec<u8> = (0..depth).flat_map(|k| image(t, 0, l, k, (0, 0, lw, lh))).collect();
                    buffer(GL_PIXEL_UNPACK_BUFFER, &[&[0x77u8; 4][..], &tight].concat());
                    glTexImage3D(t.target, li, internal, wi, hi, depth as GLsizei, 0, t.format, t.data_type, at(4));
                    n += depth as usize;
                }
            }
            no_error(&format!("PBO upload of level {l}"));
        }
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
    }
    let bytes = t.layout().bytes as usize;
    let new: Vec<(u64, usize)> =
        allocations().into_iter().filter(|a| !before.contains(a) && a.1 >= bytes && a.1 < bytes + 4096).collect();
    assert_eq!(new.len(), 1, "one allocation of the layout's {bytes} bytes for texture {}: {new:x?}", t.id);
    (name, new[0])
}

/// Every texel of every level and layer of `t`'s storage, through
/// `read_texels`, against the texels `salt_of` names.
fn check_texels(t: &Tex, storage: (u64, usize), salt_of: &dyn Fn(u32, u32, u32, u32) -> u32, what: &str) {
    let b = bind_of(t, storage);
    for l in 0..u32::from(t.levels) {
        let (lw, lh) = level_size(t, l);
        for layer in 0..level_layers(t, l) {
            let mut got = vec![0xeeu8; (lw * lh * t.bpp) as usize];
            let r = TexelRect { level: l as u8, layer, x: 0, y: 0, w: lw, h: lh };
            // SAFETY: `got` holds lh rows of lw texels; `b` names the live storage.
            unsafe { read_texels(&b, &r, got.as_mut_ptr(), lw * t.bpp) };
            for y in 0..lh {
                let want: Vec<u8> = (0..lw).flat_map(|x| texel(t, salt_of(l, layer, x, y), l, layer, x, y)).collect();
                let row = (y * lw * t.bpp) as usize;
                assert_eq!(&got[row..row + want.len()], &want[..], "{what}: level {l} layer {layer} row {y}");
            }
        }
    }
}

/// glTexSubImage2D/3D of the box (`x`, `y`, `z`, `w`, `h`, `d`) of level `l`
/// of `t` from an unpack buffer under the given row length, image height and
/// skips, the texels of salt `salt` placed where the rule says they are, the
/// rest of the buffer garbage, and the call's offset `off`.
#[allow(clippy::too_many_arguments)]
fn sub_from_pbo(
    t: &Tex,
    salt: u32,
    l: u32,
    (x, y, z): (u32, u32, u32),
    (w, h, d): (u32, u32, u32),
    (row_len, img_h): (u32, u32),
    (skip_px, skip_rows, skip_imgs): (u32, u32, u32),
    off: usize,
) {
    let bpp = t.bpp as usize;
    let (row_len, img_h) = (row_len as usize, img_h as usize);
    let total = off + ((skip_imgs + d) as usize * img_h + img_h) * row_len * bpp + 64;
    let mut data = vec![0xcdu8; total];
    for k in 0..d {
        for j in 0..h {
            for i in 0..w {
                let layer = if t.kind == Kind::Cube { z } else { z + k };
                let px = texel(t, salt, l, layer, x + i, y + j);
                let o = off
                    + (((skip_imgs + k) as usize * img_h + (skip_rows + j) as usize) * row_len
                        + (skip_px + i) as usize)
                        * bpp;
                data[o..o + bpp].copy_from_slice(&px);
            }
        }
    }
    // SAFETY: plain GL calls; the buffer holds every texel the unpack state reads.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glPixelStorei(GL_UNPACK_ROW_LENGTH, row_len as GLint);
        glPixelStorei(GL_UNPACK_IMAGE_HEIGHT, img_h as GLint);
        glPixelStorei(GL_UNPACK_SKIP_PIXELS, skip_px as GLint);
        glPixelStorei(GL_UNPACK_SKIP_ROWS, skip_rows as GLint);
        glPixelStorei(GL_UNPACK_SKIP_IMAGES, skip_imgs as GLint);
        buffer(GL_PIXEL_UNPACK_BUFFER, &data);
        let (xi, yi, wi, hi, li) = (x as GLint, y as GLint, w as GLsizei, h as GLsizei, l as GLint);
        match t.kind {
            Kind::Tex2D => glTexSubImage2D(t.target, li, xi, yi, wi, hi, t.format, t.data_type, at(off)),
            Kind::Cube => {
                glTexSubImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + z, li, xi, yi, wi, hi, t.format, t.data_type, at(off))
            }
            Kind::Array2D | Kind::Tex3D => {
                glTexSubImage3D(t.target, li, xi, yi, z as GLint, wi, hi, d as GLsizei, t.format, t.data_type, at(off))
            }
        }
        glBindBuffer(GL_PIXEL_UNPACK_BUFFER, 0);
        for p in [
            GL_UNPACK_ROW_LENGTH,
            GL_UNPACK_IMAGE_HEIGHT,
            GL_UNPACK_SKIP_PIXELS,
            GL_UNPACK_SKIP_ROWS,
            GL_UNPACK_SKIP_IMAGES,
        ] {
            glPixelStorei(p, 0);
        }
    }
    no_error("PBO sub-image");
}

/// `true` when texel (x, y) of layer `layer` of level `l` lies in the box.
fn in_box(
    (bl, bx, by, bz, bw, bh, bd): (u32, u32, u32, u32, u32, u32, u32),
    l: u32,
    layer: u32,
    x: u32,
    y: u32,
) -> bool {
    l == bl && x >= bx && x < bx + bw && y >= by && y < by + bh && layer >= bz && layer < bz + bd
}

/* ---- uploads ------------------------------------------------------------ */

#[test]
fn a_cube_is_uploaded_from_a_pbo_at_an_offset_and_sub_uploaded_into_a_face() {
    on_gc7000(|| {
        let t = &CUBE;
        let (_, storage) = upload_from_pbo(t);
        check_texels(t, storage, &|_, _, _, _| 0, "after glTexImage2D from the PBO");
        /* face 3 of level 0 and face 5 of level 2, tight rows, offsets 9 and 1 */
        let b0 = (0, 1, 2, 3, t.w - 3, t.h - 3, 1);
        let b2 = (2, 0, 1, 5, 3, 2, 1);
        sub_from_pbo(t, 1, 0, (b0.1, b0.2, b0.3), (b0.4, b0.5, 1), (b0.4, b0.5), (0, 0, 0), 9);
        sub_from_pbo(t, 1, 2, (b2.1, b2.2, b2.3), (b2.4, b2.5, 1), (b2.4, b2.5), (0, 0, 0), 1);
        check_texels(
            t,
            storage,
            &move |l, layer, x, y| u32::from(in_box(b0, l, layer, x, y) || in_box(b2, l, layer, x, y)),
            "after glTexSubImage2D from the PBO",
        );
    });
}

#[test]
fn a_cube_face_is_sub_uploaded_from_a_pbo_under_row_length_and_skips() {
    on_gc7000(|| {
        let t = &CUBE;
        let (_, storage) = upload_from_pbo(t);
        let b = (1, 1, 1, 2, 4, 3, 1);
        sub_from_pbo(t, 1, 1, (1, 1, 2), (4, 3, 1), (11, 9), (3, 2, 0), 13);
        check_texels(t, storage, &move |l, layer, x, y| u32::from(in_box(b, l, layer, x, y)), "row length and skips");
    });
}

#[test]
fn a_2d_array_layer_is_sub_uploaded_from_a_pbo_under_unpack_row_length_image_height_and_skips() {
    on_gc7000(|| {
        let t = &ARRAY;
        let (_, storage) = upload_from_pbo(t);
        check_texels(t, storage, &|_, _, _, _| 0, "after glTexImage3D from the PBO");
        /* layers 1 and 2 of level 0, a 5x3 box at (2, 1) */
        let b = (0, 2, 1, 1, 5, 3, 2);
        sub_from_pbo(t, 1, 0, (2, 1, 1), (5, 3, 2), (9, 6), (2, 1, 1), 8);
        check_texels(t, storage, &move |l, layer, x, y| u32::from(in_box(b, l, layer, x, y)), "array layers");
        /* one layer of level 1 */
        let b1 = (1, 1, 0, 2, 4, 3, 1);
        sub_from_pbo(t, 2, 1, (1, 0, 2), (4, 3, 1), (7, 5), (1, 2, 3), 0);
        check_texels(
            t,
            storage,
            &move |l, layer, x, y| {
                if in_box(b1, l, layer, x, y) {
                    2
                } else {
                    u32::from(in_box(b, l, layer, x, y))
                }
            },
            "array layer of level 1",
        );
    });
}

#[test]
fn a_3d_slice_is_sub_uploaded_from_a_pbo_under_unpack_row_length_image_height_and_skips() {
    on_gc7000(|| {
        let t = &VOLUME;
        let (_, storage) = upload_from_pbo(t);
        check_texels(t, storage, &|_, _, _, _| 0, "after glTexImage3D from the PBO");
        /* slices 1 and 2 of level 0, then slice 1 of level 1 (depth 2) */
        let b = (0, 1, 2, 1, 6, 4, 2);
        sub_from_pbo(t, 1, 0, (1, 2, 1), (6, 4, 2), (10, 7), (3, 2, 1), 11);
        let b1 = (1, 0, 1, 1, 3, 2, 1);
        sub_from_pbo(t, 2, 1, (0, 1, 1), (3, 2, 1), (5, 4), (1, 1, 2), 2);
        check_texels(
            t,
            storage,
            &move |l, layer, x, y| {
                if in_box(b1, l, layer, x, y) {
                    2
                } else {
                    u32::from(in_box(b, l, layer, x, y))
                }
            },
            "volume slices",
        );
    });
}

#[test]
fn an_rgba32f_texture_is_uploaded_and_sub_uploaded_from_a_pbo() {
    on_gc7000(|| {
        let t = &WIDE128;
        let (_, storage) = upload_from_pbo(t);
        check_texels(t, storage, &|_, _, _, _| 0, "after glTexImage2D from the PBO");
        let b = (0, 1, 2, 0, 5, 4, 1);
        sub_from_pbo(t, 1, 0, (1, 2, 0), (5, 4, 1), (8, 6), (2, 1, 0), 16);
        let b1 = (1, 1, 1, 0, 3, 3, 1);
        sub_from_pbo(t, 1, 1, (1, 1, 0), (3, 3, 1), (3, 3), (0, 0, 0), 4);
        check_texels(
            t,
            storage,
            &move |l, layer, x, y| u32::from(in_box(b, l, layer, x, y) || in_box(b1, l, layer, x, y)),
            "RGBA32F",
        );
    });
}

/* ---- readbacks ---------------------------------------------------------- */

/// glReadPixels of the box (`x`, `y`, `w`, `h`) of the bound framebuffer's
/// colour attachment into a pack buffer of `size` bytes (filled 0xee) at
/// `off`, under the pack row length and skips, then the buffer mapped and
/// returned whole.
fn read_into_pbo(
    (x, y, w, h): (u32, u32, u32, u32),
    (row_len, skip_px, skip_rows): (u32, u32, u32),
    off: usize,
    size: usize,
) -> Vec<u8> {
    buffer(GL_PIXEL_PACK_BUFFER, &vec![0xee; size]);
    // SAFETY: plain GL calls; the pack buffer holds the rows the pack state writes.
    unsafe {
        glPixelStorei(GL_PACK_ALIGNMENT, 1);
        glPixelStorei(GL_PACK_ROW_LENGTH, row_len as GLint);
        glPixelStorei(GL_PACK_SKIP_PIXELS, skip_px as GLint);
        glPixelStorei(GL_PACK_SKIP_ROWS, skip_rows as GLint);
        glReadPixels(x as GLint, y as GLint, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, off as *mut c_void);
        no_error("glReadPixels into the pack buffer");
        for p in [GL_PACK_ROW_LENGTH, GL_PACK_SKIP_PIXELS, GL_PACK_SKIP_ROWS] {
            glPixelStorei(p, 0);
        }
        let p = glMapBufferRange(GL_PIXEL_PACK_BUFFER, 0, size as GLsizeiptr, GL_MAP_READ_BIT) as *const u8;
        assert!(!p.is_null(), "glMapBufferRange of the pack buffer");
        let out = core::slice::from_raw_parts(p, size).to_vec();
        assert_eq!(glUnmapBuffer(GL_PIXEL_PACK_BUFFER), 1, "glUnmapBuffer");
        glBindBuffer(GL_PIXEL_PACK_BUFFER, 0);
        out
    }
}

/// Upload `t` tight (salt 0) and attach level `l`, layer `layer` to a
/// framebuffer; read the box into a pack buffer and compare the whole buffer.
fn read_pack_case(t: &Tex, l: u32, layer: u32, rect: (u32, u32, u32, u32), pack: (u32, u32, u32), off: usize) {
    let (_, storage) = upload_from_pbo(t);
    let _ = storage;
    let mut name: GLuint = 0;
    // SAFETY: plain GL call; the texture bound by the upload.
    unsafe {
        glGetIntegerv(
            if t.kind == Kind::Cube { GL_TEXTURE_BINDING_CUBE_MAP } else { GL_TEXTURE_BINDING_2D_ARRAY },
            (&mut name as *mut GLuint).cast(),
        )
    };
    // SAFETY: plain GL calls.
    unsafe {
        let mut fb: GLuint = 0;
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match t.kind {
            Kind::Cube => glFramebufferTexture2D(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_CUBE_MAP_POSITIVE_X + layer,
                name,
                l as GLint,
            ),
            _ => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, l as GLint, layer as GLint),
        }
        no_error("attach");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "framebuffer");
    }
    let (x, y, w, h) = rect;
    let (row_len, skip_px, skip_rows) = pack;
    let rl = if row_len == 0 { w } else { row_len } as usize;
    let size = off + (skip_rows + h) as usize * rl * 4 + 16;
    let got = read_into_pbo(rect, pack, off, size);
    let mut want = vec![0xeeu8; size];
    for j in 0..h {
        for i in 0..w {
            let o = off + ((skip_rows + j) as usize * rl + (skip_px + i) as usize) * 4;
            want[o..o + 4].copy_from_slice(&texel(t, 0, l, layer, x + i, y + j));
        }
    }
    assert_eq!(got, want, "texture {} level {l} layer {layer}: the mapped pack buffer", t.id);
}

#[test]
fn a_cube_face_is_read_into_a_pack_buffer_and_mapped() {
    on_gc7000(|| read_pack_case(&CUBE, 0, 4, (1, 2, 11, 9), (0, 0, 0), 12));
}

#[test]
fn a_cube_face_level_is_read_into_a_pack_buffer_under_row_length_and_skips() {
    on_gc7000(|| read_pack_case(&CUBE, 2, 1, (0, 1, 4, 3), (7, 2, 1), 5));
}

#[test]
fn a_2d_array_layer_is_read_into_a_pack_buffer_and_mapped() {
    on_gc7000(|| read_pack_case(&ARRAY8, 0, 2, (0, 0, 8, 8), (0, 0, 0), 0));
}

#[test]
fn a_2d_array_layer_level_is_read_into_a_pack_buffer_under_row_length_and_skips() {
    on_gc7000(|| read_pack_case(&ARRAY8, 1, 1, (1, 0, 3, 4), (6, 1, 2), 3));
}
