// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): glCopyTexImage2D, glCopyTexSubImage2D
//! and glCopyTexSubImage3D into owned tiled storage (issue #24,
//! docs/notes/gc-tiled-storage.md). On the GC7000
//! every case uploads a whole mipmap chain, copies a rectangle of a
//! framebuffer into it at odd offsets and sizes that cross 4x4 tiles, then
//! reads EVERY texel of EVERY level and layer back through `read_texels` and
//! compares it with the texels the model expects: the copied rectangle holds
//! the source's pixels and everything else (the rest of the level, the other
//! layers and faces, the other levels) is unchanged.
//!
//! - glCopyTexSubImage2D into a cube face at level 0 and at level 1 of a
//!   mipmapped cube;
//! - glCopyTexSubImage3D into one layer of a mipmapped 2D array and into
//!   one slice of a mipmapped 3D texture, at levels 0 and 1;
//! - glCopyTexImage2D redefining a face of a cube with a level-0 copy, and
//!   defining all of a cube's chain by copies alone;
//! - glCopyTexSubImage2D into a level of an RGBA16F and of an RGBA32F
//!   mipmapped 2D texture (64- and 128-bit texels, owned too), from a
//!   framebuffer of the same format. Where the GL core refuses the
//!   framebuffer (ES 3.0 makes float colour buffers renderable only with an
//!   extension), the case says so and ends there.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_copytex
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect};
use yakogl::backend::{GLES_SURF_FLOAT_FIRST, GLES_SURF_RGBA32F, HOST_FLOAT_RT_FORMATS};
use yakogl::backend::{GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8};
use yakogl::backend::{GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned;

/* ---- the stand-in OSAL (as tests/gc_tiled_storage_wide128.rs) -------- */

struct Alloc {
    mem: Box<[u64]>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: BTreeMap<u64, u64>,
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
        let at = p.bump.entry(heap_base).or_insert(0);
        let gpu = heap_base + 0x1000 + *at;
        *at += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem });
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

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the textures ------------------------------------------------------- */

#[derive(Clone, Copy)]
struct Format {
    internal: GLenum,
    data_type: GLenum,
    texfmt: u8,
    bpp: u32,
}

const RGBA8: Format = Format { internal: GL_RGBA8, data_type: GL_UNSIGNED_BYTE, texfmt: GLES_TEXFMT_RGBA8, bpp: 4 };
const RGBA16F: Format = Format { internal: GL_RGBA16F, data_type: GL_HALF_FLOAT, texfmt: GLES_TEXFMT_RGBA16F, bpp: 8 };
const RGBA32F: Format = Format { internal: GL_RGBA32F, data_type: GL_FLOAT, texfmt: GLES_TEXFMT_RGBA32F, bpp: 16 };

/// One texture of a case: target, format, level-0 size, layers (an array's
/// layers, a 3D texture's depth, 1 for 2D, 6 for a cube).
#[derive(Clone, Copy)]
struct Tex {
    target: GLenum,
    type_: u8,
    fmt: Format,
    w: u32,
    h: u32,
    layers: u32,
}

impl Tex {
    fn levels(&self) -> u8 {
        let side = if self.target == GL_TEXTURE_3D { self.w.max(self.h).max(self.layers) } else { self.w.max(self.h) };
        (32 - side.leading_zeros()) as u8
    }
    fn level_layers(&self, l: u32) -> u32 {
        if self.target == GL_TEXTURE_3D {
            (self.layers >> l).max(1)
        } else {
            self.layers
        }
    }
    fn size(&self, l: u32) -> (u32, u32) {
        ((self.w >> l).max(1), (self.h >> l).max(1))
    }
}

/// The bytes of texel (x, y) of layer `layer` of level `l` from image
/// `step`; exact in every format.
fn texel(fmt: Format, step: u32, l: u32, layer: u32, x: u32, y: u32) -> Vec<u8> {
    let v = [step * 16 + l, layer + 1, x + 1, y + 1];
    match fmt.bpp {
        4 => v.iter().map(|&n| (n ^ 0x40) as u8).collect(),
        8 => v.iter().flat_map(|&n| ((0x3c00 + n) as u16).to_le_bytes()).collect(),
        _ => v.iter().flat_map(|&n| (1.0f32 + n as f32 / 1024.0).to_le_bytes()).collect(),
    }
}

fn image(fmt: Format, step: u32, l: u32, layer: u32, w: u32, h: u32) -> Vec<u8> {
    (0..h).flat_map(|y| (0..w).flat_map(move |x| texel(fmt, step, l, layer, x, y))).collect()
}

/// What each (level, layer) must hold, rows packed.
type Want = BTreeMap<(u32, u32), Vec<u8>>;

/// Channel `ch` of source pixel (x, y), as the byte the GL core's copy path
/// carries: it reads the framebuffer as RGBA8 (`texture_copy_from_fb`), so
/// a copy into a float texture is exact only for values a byte holds.
fn src_byte(x: u32, y: u32, ch: u32) -> u8 {
    ((x * 16 + y * 3 + ch * 61 + 7) % 255 + 1) as u8
}

/// The half of k/255 (0 < k <= 255), rounded toward zero as the GL core's
/// float_to_half does when the copy path widens a byte to a half.
fn half_of_byte(k: u8) -> u16 {
    let v = (f32::from(k) / 255.0).to_bits();
    let exp = (v >> 23) + 15 - 127;
    (exp << 10 | (v & 0x7f_ffff) >> 13) as u16
}

/// Pixel (x, y) of the copy source in format `fmt`, and what the copy leaves in a texture of `fmt`.
fn src_texel(fmt: Format, x: u32, y: u32) -> Vec<u8> {
    (0..4)
        .flat_map(|ch| {
            let k = src_byte(x, y, ch);
            match fmt.bpp {
                4 => vec![k],
                8 => half_of_byte(k).to_le_bytes().to_vec(),
                _ => (f32::from(k) / 255.0).to_le_bytes().to_vec(),
            }
        })
        .collect()
}
const SRC_SIZE: u32 = 16;

/// Upload the whole chain of `t` (every level, face and layer from its own
/// image) and record it in `want`.
fn upload_chain(t: &Tex, want: &mut Want) {
    let f = t.fmt;
    let internal = f.internal as GLint;
    for l in 0..u32::from(t.levels()) {
        let (w, h) = t.size(l);
        let (li, wi, hi) = (l as GLint, w as GLsizei, h as GLsizei);
        let d = t.level_layers(l);
        // SAFETY: plain GL calls; each image holds the texels of its size.
        unsafe {
            match t.target {
                GL_TEXTURE_2D => {
                    let img = image(f, 0, l, 0, w, h);
                    glTexImage2D(t.target, li, internal, wi, hi, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
                    want.insert((l, 0), img);
                }
                GL_TEXTURE_CUBE_MAP => {
                    for face in 0..6 {
                        let img = image(f, 0, l, face, w, h);
                        let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                        glTexImage2D(target, li, internal, wi, hi, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
                        want.insert((l, face), img);
                    }
                }
                _ => {
                    let img: Vec<u8> = (0..d).flat_map(|k| image(f, 0, l, k, w, h)).collect();
                    glTexImage3D(
                        t.target,
                        li,
                        internal,
                        wi,
                        hi,
                        d as GLsizei,
                        0,
                        GL_RGBA,
                        f.data_type,
                        img.as_ptr().cast(),
                    );
                    for k in 0..d {
                        want.insert((l, k), image(f, 0, l, k, w, h));
                    }
                }
            }
        }
        no_error(&format!("upload level {l}"));
    }
}

/// Make texture `t` bound on unit 0 and return its name.
fn gen_bind(t: &Tex) -> GLuint {
    let mut name: GLuint = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
    }
    name
}

/// A 16x16 texture of `fmt` holding image `SRC_STEP`, attached to a
/// framebuffer that is left bound. `None` when the GL core says the
/// framebuffer is incomplete.
fn source(fmt: Format) -> Option<GLuint> {
    let img: Vec<u8> = (0..SRC_SIZE).flat_map(|y| (0..SRC_SIZE).flat_map(move |x| src_texel(fmt, x, y))).collect();
    let mut name: GLuint = 0;
    let mut fbo: GLuint = 0;
    // SAFETY: plain GL calls; `img` holds 16x16 texels.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            fmt.internal as GLint,
            SRC_SIZE as GLsizei,
            SRC_SIZE as GLsizei,
            0,
            GL_RGBA,
            fmt.data_type,
            img.as_ptr().cast(),
        );
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, name, 0);
        if glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE {
            return None;
        }
    }
    no_error("source");
    Some(fbo)
}

/// Record in `want` a copy of source rectangle (sx, sy) into (dx, dy) of
/// (`level`, `layer`).
fn expect_copy(
    t: &Tex,
    want: &mut Want,
    level: u32,
    layer: u32,
    (dx, dy): (u32, u32),
    (sx, sy): (u32, u32),
    (w, h): (u32, u32),
) {
    let bpp = t.fmt.bpp as usize;
    let (lw, _) = t.size(level);
    let img = want.get_mut(&(level, layer)).expect("a level that was uploaded");
    for j in 0..h {
        for i in 0..w {
            let o = (((dy + j) * lw + dx + i) as usize) * bpp;
            img[o..o + bpp].copy_from_slice(&src_texel(t.fmt, sx + i, sy + j));
        }
    }
}

/// Read every level and layer of texture `name` back and compare with `want`.
fn verify(t: &Tex, name: GLuint, want: &Want) {
    let levels = t.levels();
    let layout = owned::layout_of(t.type_, t.fmt.texfmt, t.w, t.h, t.layers, levels).expect("an owned layout");
    let c = yakogl::gl::context::current().expect("a current context");
    let slot = yakogl::gl::names::slot_of(c, yakogl::gl::names::Kind::Texture, name).expect("a texture name");
    let tex = &c.objs_ref().textures[slot as usize];
    assert!(tex.used && tex.target == t.target, "the texture");
    assert_eq!(tex.chain_levels, levels, "the chain's levels");
    let mem = tex.mem;
    assert!(mem.size >= layout.bytes as usize, "storage of {} bytes for a layout of {}", mem.size, layout.bytes);
    let b = GlesTextureBind {
        format: t.fmt.texfmt,
        type_: t.type_,
        layers: t.layers as u16,
        base_gpu: mem.gpu,
        cpu: mem.cpu as *const c_void,
        width: t.w,
        height: t.h,
        bytes: mem.size as u32,
        mip_levels: levels,
        owned: 1,
        ..GlesTextureBind::ZERO
    };
    for l in 0..u32::from(levels) {
        let (lw, lh) = t.size(l);
        for k in 0..t.level_layers(l) {
            let pitch = lw * t.fmt.bpp;
            let mut got = vec![0xeeu8; (pitch * lh) as usize];
            let r = TexelRect { level: l as u8, layer: k, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
            // SAFETY: `got` holds lh rows of lw texels; `b` names the live storage.
            unsafe { read_texels(&b, &r, got.as_mut_ptr(), pitch) };
            let w = want.get(&(l, k)).unwrap_or_else(|| panic!("level {l} layer {k} was never defined"));
            if &got != w {
                let first = got.iter().zip(w).position(|(a, b)| a != b).unwrap();
                let texel_at = first / t.fmt.bpp as usize;
                panic!(
                    "level {l} ({lw}x{lh}) layer {k}: first differing texel ({}, {}): got {:02x?}, want {:02x?}",
                    texel_at as u32 % lw,
                    texel_at as u32 / lw,
                    &got[texel_at * t.fmt.bpp as usize..][..t.fmt.bpp as usize],
                    &w[texel_at * t.fmt.bpp as usize..][..t.fmt.bpp as usize]
                );
            }
        }
    }
}

/// One copy of a case: `(level, layer, dst xy, src xy, size)`.
type Copy = (u32, u32, (u32, u32), (u32, u32), (u32, u32));

/// Upload `t`'s chain, then do the sub-image copies `copies` from a source
/// framebuffer of format `src`, then verify. Returns false (after saying
/// so) if the GL core refuses the source framebuffer.
fn sub_copies(t: &Tex, src: Format, copies: &[Copy]) -> bool {
    let mut want = Want::new();
    let name = gen_bind(t);
    upload_chain(t, &mut want);
    let Some(fbo) = source(src) else {
        eprintln!("copytex: the {:#x} source framebuffer is incomplete in this GL core; case not run", src.internal);
        return false;
    };
    // the copy target is bound on unit 0 again (source() bound its own texture)
    // SAFETY: plain GL call.
    unsafe { glBindTexture(t.target, name) };
    for &(l, k, (dx, dy), (sx, sy), (w, h)) in copies {
        let (li, dx_, dy_, sx_, sy_, w_, h_) =
            (l as GLint, dx as GLint, dy as GLint, sx as GLint, sy as GLint, w as GLsizei, h as GLsizei);
        // SAFETY: plain GL calls.
        unsafe {
            match t.target {
                GL_TEXTURE_CUBE_MAP | GL_TEXTURE_2D => {
                    let target = if t.target == GL_TEXTURE_2D { t.target } else { GL_TEXTURE_CUBE_MAP_POSITIVE_X + k };
                    glCopyTexSubImage2D(target, li, dx_, dy_, sx_, sy_, w_, h_)
                }
                _ => glCopyTexSubImage3D(t.target, li, dx_, dy_, k as GLint, sx_, sy_, w_, h_),
            }
        }
        no_error(&format!("glCopyTexSubImage level {l} layer {k}"));
        expect_copy(t, &mut want, l, k, (dx, dy), (sx, sy), (w, h));
    }
    verify(t, name, &want);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
    }
    true
}

const CUBE: Tex = Tex { target: GL_TEXTURE_CUBE_MAP, type_: GLES_TEXTYPE_CUBE, fmt: RGBA8, w: 12, h: 12, layers: 6 };
const ARRAY: Tex =
    Tex { target: GL_TEXTURE_2D_ARRAY, type_: GLES_TEXTYPE_2D_ARRAY, fmt: RGBA8, w: 12, h: 11, layers: 3 };
const VOLUME: Tex = Tex { target: GL_TEXTURE_3D, type_: GLES_TEXTYPE_3D, fmt: RGBA8, w: 11, h: 9, layers: 6 };

#[test]
fn copy_tex_sub_image_2d_into_a_cube_face_at_level_0() {
    on_gc7000(|| assert!(sub_copies(&CUBE, RGBA8, &[(0, 3, (3, 1), (2, 5), (7, 9))])));
}

#[test]
fn copy_tex_sub_image_2d_into_a_cube_face_at_level_1() {
    on_gc7000(|| assert!(sub_copies(&CUBE, RGBA8, &[(1, 4, (1, 1), (5, 3), (5, 3))])));
}

#[test]
fn copy_tex_sub_image_2d_into_two_faces_of_two_levels_of_a_cube() {
    on_gc7000(|| {
        let copies = [(0, 0, (1, 3), (1, 1), (9, 7)), (1, 5, (3, 0), (4, 4), (3, 6)), (0, 1, (5, 5), (0, 9), (7, 7))];
        assert!(sub_copies(&CUBE, RGBA8, &copies));
    });
}

#[test]
fn copy_tex_sub_image_3d_into_a_layer_of_a_mipmapped_2d_array() {
    on_gc7000(|| {
        let copies = [(0, 1, (5, 3), (1, 2), (7, 5)), (1, 2, (1, 1), (3, 4), (4, 3))];
        assert!(sub_copies(&ARRAY, RGBA8, &copies));
    });
}

#[test]
fn copy_tex_sub_image_3d_into_a_slice_of_a_mipmapped_3d_texture() {
    on_gc7000(|| {
        let copies = [(0, 2, (3, 1), (2, 6), (7, 5)), (1, 1, (1, 1), (6, 3), (3, 3))];
        assert!(sub_copies(&VOLUME, RGBA8, &copies));
    });
}

/// glCopyTexImage2D of face 3 at level 0 with the size the face holds
/// redefines it from the framebuffer; the other faces and the levels above
/// keep their texels.
#[test]
fn copy_tex_image_2d_redefines_a_cube_face() {
    on_gc7000(|| {
        let t = CUBE;
        let mut want = Want::new();
        let name = gen_bind(&t);
        upload_chain(&t, &mut want);
        let fbo = source(RGBA8).expect("an RGBA8 source framebuffer");
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(t.target, name);
            glCopyTexImage2D(GL_TEXTURE_CUBE_MAP_POSITIVE_X + 3, 0, GL_RGBA8, 2, 3, 12, 12, 0);
        }
        no_error("glCopyTexImage2D");
        expect_copy(&t, &mut want, 0, 3, (0, 0), (2, 3), (12, 12));
        verify(&t, name, &want);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
        }
    });
}

/// A 5x5 cube whose every face of levels 0, 1 and 2 comes from
/// glCopyTexImage2D alone.
#[test]
fn copy_tex_image_2d_defines_a_whole_cube_chain() {
    on_gc7000(|| {
        let t = Tex { w: 5, h: 5, ..CUBE };
        let name = gen_bind(&t);
        let fbo = source(RGBA8).expect("an RGBA8 source framebuffer");
        let mut want = Want::new();
        // SAFETY: plain GL calls.
        unsafe { glBindTexture(t.target, name) };
        for l in 0..3u32 {
            let (w, h) = t.size(l);
            for face in 0..6u32 {
                let (sx, sy) = (face + l, 2 * l + 1);
                // SAFETY: plain GL call.
                unsafe {
                    glCopyTexImage2D(
                        GL_TEXTURE_CUBE_MAP_POSITIVE_X + face,
                        l as GLint,
                        GL_RGBA8,
                        sx as GLint,
                        sy as GLint,
                        w as GLsizei,
                        h as GLsizei,
                        0,
                    )
                };
                no_error("glCopyTexImage2D");
                let mut img = vec![0u8; (w * h * 4) as usize];
                want.insert((l, face), core::mem::take(&mut img));
                let tw = Tex { w: 5, h: 5, ..t };
                expect_copy(&tw, &mut want, l, face, (0, 0), (sx, sy), (w, h));
            }
        }
        verify(&t, name, &want);
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &fbo);
        }
    });
}

fn wide_2d(fmt: Format) -> Tex {
    Tex { target: GL_TEXTURE_2D, type_: GLES_TEXTYPE_2D, fmt, w: 13, h: 11, layers: 1 }
}

#[test]
fn copy_tex_sub_image_2d_into_a_64_bit_texture() {
    on_gc7000(|| {
        let copies = [(0, 0, (3, 1), (2, 5), (7, 5)), (1, 0, (1, 1), (4, 4), (4, 3))];
        assert!(sub_copies(&wide_2d(RGBA16F), RGBA16F, &copies));
    });
}

#[test]
fn copy_tex_sub_image_2d_into_a_128_bit_texture() {
    on_gc7000(|| {
        let copies = [(0, 0, (3, 1), (2, 5), (7, 5)), (1, 0, (1, 1), (4, 4), (4, 3))];
        /* RGBA32F takes a copy of its own component sizes only (ES 3.0.6
         * 3.8.5), and an RGBA32F framebuffer needs the rules of
         * EXT_color_buffer_float, which a host test turns on */
        struct FloatTargets;
        impl Drop for FloatTargets {
            fn drop(&mut self) {
                HOST_R32F_RT.store(false, core::sync::atomic::Ordering::Relaxed);
                HOST_FLOAT_RT_FORMATS.store(0, core::sync::atomic::Ordering::Relaxed);
            }
        }
        HOST_R32F_RT.store(true, core::sync::atomic::Ordering::Relaxed);
        let rgba32f = 1 << (GLES_SURF_RGBA32F - GLES_SURF_FLOAT_FIRST);
        HOST_FLOAT_RT_FORMATS.store(rgba32f, core::sync::atomic::Ordering::Relaxed);
        let _off = FloatTargets;
        assert!(sub_copies(&wide_2d(RGBA32F), RGBA32F, &copies));
    });
}
