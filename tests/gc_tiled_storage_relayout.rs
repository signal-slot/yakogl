// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000UL (i.MX8MP, Armadillo-X2): when the GL core lays a texture out
//! again and keeps the levels it already holds, an owned texture (one TILED
//! resource the back end owns, issue #24, docs/notes/gc-tiled-storage.md
//! section 2 row 15) keeps their texels. The old levels are untiled through
//! the `read_texels` hook and tiled into the new layout through
//! `write_texels`; a linear copy of the tiled bytes would scramble them.
//!
//! With `vivante::owned::set_enabled(true)` each case uploads a texture one
//! level at a time, in an order that makes the GL core re-lay it out:
//!
//! - a non-power-of-two 2D texture of 64-bit (RGBA16F) and 128-bit
//!   (RGBA32F: two G32R32 planes a level) texels, 13x9, uploaded level 0
//!   first: its level 1 grows the chain from one level to four
//!   (`grow_npot_chain`);
//! - a 2D texture of each of those formats whose levels 3 and 2 come first
//!   and imply two chains in turn (64x8, then 64x4): level 3 is kept across
//!   the second (`relayout_keeping_levels`);
//! - a cube whose level 1 comes first (a 4x4 chain), then a 5x5 level 0 (a
//!   new level-0 size: the cube is laid out again), then its levels 1 and
//!   2, which grow the chain and keep level 0's six faces;
//! - a 12x5 2D array of 3 layers whose levels above 0 grow its chain;
//! - an 8x5x6 3D texture whose level 1 comes first (an 8x4x6 chain), then
//!   its level 0, which lays the chain out again keeping level 1
//!   (`relayout_3d_keeping_levels`), in RGBA8 and in RGBA32F.
//!
//! Every upload reports no GL error. At the end every level and layer of
//! the chain is read back with `read_texels` from the storage the texture
//! holds and compared with the texels last uploaded to it. Each case keeps
//! a level that spans more than one 4x4 tile and moves in the new layout,
//! so a linear copy of the old storage fails all of them (checked by
//! turning the owned branch of the three re-layout paths off).
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_tiled_storage_relayout
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::backend::{read_texels, GlesTextureBind, TexelRect};
use yakogl::backend::{GLES_TEXFMT_RGBA16F, GLES_TEXFMT_RGBA32F, GLES_TEXFMT_RGBA8};
use yakogl::backend::{GLES_TEXTYPE_2D, GLES_TEXTYPE_2D_ARRAY, GLES_TEXTYPE_3D, GLES_TEXTYPE_CUBE};
use yakogl::gl::consts::*;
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

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/* ---- the textures ------------------------------------------------------- */

/// A texel format of this file: GL's names for it and the storage's.
#[derive(Clone, Copy)]
struct Format {
    internal: GLenum,
    data_type: GLenum,
    texfmt: u8,
    bpp: u32,
}

const RGBA8: Format = Format { internal: GL_RGBA8, data_type: GL_UNSIGNED_BYTE, texfmt: GLES_TEXFMT_RGBA8, bpp: 4 };
/// 64-bit texels: one plane.
const RGBA16F: Format = Format { internal: GL_RGBA16F, data_type: GL_HALF_FLOAT, texfmt: GLES_TEXFMT_RGBA16F, bpp: 8 };
/// 128-bit texels: two G32R32 planes a level.
const RGBA32F: Format = Format { internal: GL_RGBA32F, data_type: GL_FLOAT, texfmt: GLES_TEXFMT_RGBA32F, bpp: 16 };

/// One texture of a case: its target and format, and the level-0 size of
/// the chain it ends with.
#[derive(Clone, Copy)]
struct Tex {
    target: GLenum,
    type_: u8,
    fmt: Format,
    w: u32,
    h: u32,
    /// An array's layers or a 3D texture's depth; 1 for 2D; 6 for a cube.
    layers: u32,
}

impl Tex {
    /// The levels of the chain GL gives the final level 0.
    fn levels(&self) -> u8 {
        let side = if self.target == GL_TEXTURE_3D { self.w.max(self.h).max(self.layers) } else { self.w.max(self.h) };
        (32 - side.leading_zeros()) as u8
    }

    /// Layers level `l` of the final chain holds.
    fn level_layers(&self, l: u32) -> u32 {
        if self.target == GL_TEXTURE_3D {
            (self.layers >> l).max(1)
        } else {
            self.layers
        }
    }
}

/// The bytes of texel (x, y) of layer `layer` of level `l` from upload
/// `step`: they name all of those, and each value is exact in the format (a
/// half or a float of 1 + n/1024, a byte).
fn texel(fmt: Format, step: u32, l: u32, layer: u32, x: u32, y: u32) -> Vec<u8> {
    let v = [step * 16 + l, layer + 1, x + 1, y + 1];
    match fmt.bpp {
        4 => v.iter().map(|&n| (n ^ 0x40) as u8).collect(),
        8 => v.iter().flat_map(|&n| ((0x3c00 + n) as u16).to_le_bytes()).collect(),
        _ => v.iter().flat_map(|&n| (1.0f32 + n as f32 / 1024.0).to_le_bytes()).collect(),
    }
}

/// The `w x h` image of one layer as GL takes it, rows packed.
fn image(fmt: Format, step: u32, l: u32, layer: u32, w: u32, h: u32) -> Vec<u8> {
    (0..h).flat_map(|y| (0..w).flat_map(move |x| texel(fmt, step, l, layer, x, y))).collect()
}

/// What each (level, layer) of a texture must hold: the image last uploaded.
type Want = BTreeMap<(u32, u32), Vec<u8>>;

/// Upload `step`: level `l` of `t` at `w x h` (by `d` layers for an array or
/// a 3D texture; every face of a cube), recorded in `want`.
fn upload(t: &Tex, want: &mut Want, step: u32, l: u32, (w, h, d): (u32, u32, u32)) {
    let f = t.fmt;
    let (li, wi, hi) = (l as GLint, w as GLsizei, h as GLsizei);
    let internal = f.internal as GLint;
    // SAFETY: plain GL calls; each image holds the texels of its size.
    unsafe {
        match t.target {
            GL_TEXTURE_2D => {
                let img = image(f, step, l, 0, w, h);
                glTexImage2D(t.target, li, internal, wi, hi, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
                want.insert((l, 0), img);
            }
            GL_TEXTURE_CUBE_MAP => {
                for face in 0..6 {
                    let img = image(f, step, l, face, w, h);
                    let target = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                    glTexImage2D(target, li, internal, wi, hi, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
                    want.insert((l, face), img);
                }
            }
            _ => {
                let img: Vec<u8> = (0..d).flat_map(|k| image(f, step, l, k, w, h)).collect();
                let di = d as GLsizei;
                glTexImage3D(t.target, li, internal, wi, hi, di, 0, GL_RGBA, f.data_type, img.as_ptr().cast());
                for k in 0..d {
                    want.insert((l, k), image(f, step, l, k, w, h));
                }
            }
        }
    }
    no_error(&format!("upload {step}: level {l} {w}x{h}x{d}"));
}

/// Make `t`, run its uploads (`(level, (w, h, d))`, in order), then read
/// every level and layer of its final chain back through `read_texels` and
/// compare each with the image last uploaded to it. A level the final
/// chain holds must have been uploaded at its size, so `want` names them
/// all.
fn check(t: &Tex, uploads: &[(u32, (u32, u32, u32))]) {
    let mut name: GLuint = 0;
    let mut want = Want::new();
    // SAFETY: plain GL calls.
    unsafe {
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glGenTextures(1, &mut name);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(t.target, name);
    }
    for (step, &(l, size)) in uploads.iter().enumerate() {
        upload(t, &mut want, step as u32, l, size);
    }
    let levels = t.levels();
    let layout = owned::layout_of(t.type_, t.fmt.texfmt, t.w, t.h, t.layers, levels).expect("an owned layout");
    /* the storage the GL core holds for the texture now: a re-layout may
     * have kept the old allocation where it was large enough */
    let c = yakogl::gl::context::current().expect("a current context");
    let mut live = c.objs_ref().textures.iter().filter(|x| x.used && x.target == t.target);
    let tex = live.next().expect("the texture");
    assert!(live.next().is_none(), "one texture of the target alive");
    assert_eq!(tex.chain_levels, levels, "the final chain's levels");
    let mem = tex.mem;
    assert!(mem.size >= layout.bytes as usize, "storage of {} bytes for a layout of {}", mem.size, layout.bytes);
    assert_eq!(mem.gpu % u64::from(layout.align.max(1)), 0, "storage on the layout's {}-byte base", layout.align);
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
        let (lw, lh) = ((t.w >> l).max(1), (t.h >> l).max(1));
        for k in 0..t.level_layers(l) {
            let pitch = lw * t.fmt.bpp;
            let mut got = vec![0xeeu8; (pitch * lh) as usize];
            let r = TexelRect { level: l as u8, layer: k, x: 0, y: 0, w: lw, h: lh, ..Default::default() };
            // SAFETY: `got` holds lh rows of lw texels; `b` names the live storage.
            unsafe { read_texels(&b, &r, got.as_mut_ptr(), pitch) };
            let w = want.get(&(l, k)).unwrap_or_else(|| panic!("level {l} layer {k} was never uploaded"));
            assert_eq!(&got, w, "level {l} ({lw}x{lh}) layer {k}: the texels last uploaded");
        }
    }
    // SAFETY: plain GL calls.
    unsafe { glDeleteTextures(1, &name) };
    no_error("glDeleteTextures");
}

const fn tex_2d(fmt: Format, w: u32, h: u32) -> Tex {
    Tex { target: GL_TEXTURE_2D, type_: GLES_TEXTYPE_2D, fmt, w, h, layers: 1 }
}

/// 13x9 level 0 first, then 6x4, 3x2 and 1x1: the one-level NPOT storage
/// grows to four levels when level 1 comes, keeping level 0.
fn npot_chain_grows(fmt: Format) {
    on_gc7000(|| {
        check(&tex_2d(fmt, 13, 9), &[(0, (13, 9, 1)), (1, (6, 4, 1)), (2, (3, 2, 1)), (3, (1, 1, 1))]);
    });
}

/// Level 3 at 8x1 (a 64x8 chain), level 2 at 16x1 (a 64x4 chain: laid out
/// again, level 3 kept), then the other levels. The two chains' level 0s
/// pad to other heights, so level 3 moves; it spans two tiles, so its tiled
/// bytes are not its linear row. Power-of-two chains: a non-power-of-two
/// level 0 has one level until a level is defined on top of it, so a level
/// uploaded before it is held nowhere, owned or not.
fn levels_before_level_0_are_kept(fmt: Format) {
    on_gc7000(|| {
        check(
            &tex_2d(fmt, 64, 4),
            &[
                (3, (8, 1, 1)),
                (2, (16, 1, 1)),
                (0, (64, 4, 1)),
                (1, (32, 2, 1)),
                (4, (4, 1, 1)),
                (5, (2, 1, 1)),
                (6, (1, 1, 1)),
            ],
        );
    });
}

#[test]
fn a_64_bit_npot_2d_texture_keeps_level_0_when_its_chain_grows() {
    npot_chain_grows(RGBA16F);
}

#[test]
fn a_128_bit_npot_2d_texture_keeps_both_planes_of_level_0_when_its_chain_grows() {
    npot_chain_grows(RGBA32F);
}

#[test]
fn a_64_bit_2d_texture_keeps_a_level_uploaded_before_level_0_across_a_relayout() {
    levels_before_level_0_are_kept(RGBA16F);
}

#[test]
fn a_128_bit_2d_texture_keeps_a_level_uploaded_before_level_0_across_a_relayout() {
    levels_before_level_0_are_kept(RGBA32F);
}

/// Level 1 of every face at 2x2 (a 4x4 chain), level 0 at 5x5 (a new
/// level-0 size: laid out again), then levels 1 and 2 at the 5x5 chain's
/// sizes: level 1 grows the chain, keeping level 0 of all six faces.
#[test]
fn a_cube_relaid_out_by_a_new_level_0_size_keeps_its_faces() {
    on_gc7000(|| {
        let cube = Tex { target: GL_TEXTURE_CUBE_MAP, type_: GLES_TEXTYPE_CUBE, fmt: RGBA8, w: 5, h: 5, layers: 6 };
        check(&cube, &[(1, (2, 2, 1)), (0, (5, 5, 1)), (1, (2, 2, 1)), (2, (1, 1, 1))]);
    });
}

/// A 12x5 array of 3 layers, level 0 first: level 1 grows the chain,
/// keeping level 0's layers; levels 2 and 3 fill it.
#[test]
fn a_2d_array_keeps_its_layers_when_its_chain_grows() {
    on_gc7000(|| {
        let array =
            Tex { target: GL_TEXTURE_2D_ARRAY, type_: GLES_TEXTYPE_2D_ARRAY, fmt: RGBA8, w: 12, h: 5, layers: 3 };
        check(&array, &[(0, (12, 5, 3)), (1, (6, 2, 3)), (2, (3, 1, 3)), (3, (1, 1, 3))]);
    });
}

/// Level 1 at 4x2x3 (an 8x4x6 chain), then level 0 at 8x5x6 (its level 1
/// is 4x2x3 too: laid out again, level 1 kept), then levels 2 and 3.
#[test]
fn a_3d_texture_keeps_a_level_uploaded_before_level_0_across_a_relayout() {
    on_gc7000(|| {
        let volume = Tex { target: GL_TEXTURE_3D, type_: GLES_TEXTYPE_3D, fmt: RGBA8, w: 8, h: 5, layers: 6 };
        check(&volume, &[(1, (4, 2, 3)), (0, (8, 5, 6)), (2, (2, 1, 1)), (3, (1, 1, 1))]);
    });
}

/// The 128-bit class in a 3D texture: both planes of the level kept across
/// the re-layout.
#[test]
fn a_128_bit_3d_texture_keeps_both_planes_across_a_relayout() {
    on_gc7000(|| {
        let volume = Tex { target: GL_TEXTURE_3D, type_: GLES_TEXTYPE_3D, fmt: RGBA32F, w: 8, h: 5, layers: 6 };
        check(&volume, &[(1, (4, 2, 3)), (0, (8, 5, 6)), (2, (2, 1, 1)), (3, (1, 1, 1))]);
    });
}
