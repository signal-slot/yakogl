// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The depth of a cube, array or 2D depth texture when draws switch faces
//! or layers, over the GC7000UL (Vivante) host back end (plan item
//! tests-owned-dsswitch; docs/notes/blit-depth-layers.md; the scenarios of
//! tests/es3_depth_image_switch.rs over the real GL core and the real
//! Vivante table).
//!
//! Owned storage is on (`owned::set_enabled(true)`): a depth texture level
//! is one SUPER_TILED D24S8 resource the draw attaches in place
//! (`GlesDraw::depth_owned_gpu`, Vivante `owned_depth`). There is no depth
//! plane to switch, seed or resolve (`ds_cache` serves depth renderbuffers
//! only), so each test pins what the old plane tests were for: the images of
//! a texture keep their own depth when the depth attachment moves between
//! them, and a CPU texel written through GL lands in the image written and
//! in no other. The texels are read from the owned resource itself
//! (`owned::read_depth_rect` on `owned::depth_layout`, D24S8 words), not
//! from the GL core's linear chain. The GPU draws nothing (every kick is
//! kept, none executed), so a draw is a clear of an FBO with a colour
//! renderbuffer and no shader is needed; a depth clear does not show in the
//! texels here, and each test pins that the draws leave the images as they
//! were. Expected values come from the model in this file (`image_depth`),
//! not from the code; a texel is compared after the 24-bit round trip.
//!
//! HOST-ONLY: API verdicts on the host back end, never pictures and not a
//! board result (tools/cts/README.md 2b).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test es3_depth_image_switch_gc
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::Mutex;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::*;
use yakogl::gl::hooks::TexelAspect;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::vivante::backend::yakogl_backend_vivante;
use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
use yakogl::vivante::owned::{self, Kind as OwnedKind};

/// The online compiler's store is one static for the process: every test
/// takes this lock.
static STORE: Mutex<()> = Mutex::new(());

/* ---- the stand-in OSAL: host memory, every kick accepted ------------------- */

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Box<[u64]>>,
    bump: BTreeMap<u64, u64>,
    fence: i64,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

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
        p.allocs.insert(gpu, mem);
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor; it is cleared (the OSAL contract).
    unsafe {
        let m = *mem;
        with_platform(|p| p.allocs.remove(&m.gpu));
        *mem = OsalGpuMem::ZERO;
    }
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != core::mem::size_of::<GcKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live GcKick of that size.
    let k = unsafe { *(kick as *const GcKick) };
    with_platform(|p| {
        if k.magic != GC_KICK_MAGIC || !p.allocs.contains_key(&k.stream_gpu) {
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

/// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
/// 64x64 context; the lock serialises the tests.
fn on_gc7000(case: impl FnOnce()) {
    let _g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: the guard serialises the tests; the tables are statics.
    let ctx = unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
        /* owned tiled storage, before any texture has storage */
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
        owned::set_enabled(false);
    }
    with_platform(|p| {
        /* leaked, not freed, as tests/es3_mrt4_gc.rs */
        for (_, m) in core::mem::take(&mut p.allocs) {
            core::mem::forget(m);
        }
    });
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/* ---- objects ----------------------------------------------------------- */

const SIDE: u32 = 4;
const D32F: (GLenum, GLenum, GLenum) = (GL_DEPTH_COMPONENT32F, GL_DEPTH_COMPONENT, GL_FLOAT);

/// The depth of the whole-plane clears of the draws, in order; all below 0.5,
/// so no clear is mistaken for an image's seeded rows.
const CLEAR_A: f32 = 0.125;
const CLEAR_B: f32 = 0.25;
const CLEAR_C: f32 = 0.375;

const FACES: [GLenum; 6] = [
    GL_TEXTURE_CUBE_MAP_POSITIVE_X,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_X,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Y,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Y,
    GL_TEXTURE_CUBE_MAP_POSITIVE_Z,
    GL_TEXTURE_CUBE_MAP_NEGATIVE_Z,
];

#[derive(Clone, Copy, Debug)]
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
}

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

/// The depth the test puts into image `k` at (x, y): a ramp per image from
/// 0.5 up, exact in f32.
fn image_depth(k: u32, x: u32, y: u32) -> f32 {
    (k * 256 + y * 16 + x) as f32 / 65536.0 + 0.5
}

fn rows(f: impl Fn(u32, u32) -> f32) -> Vec<f32> {
    (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect()
}

/// What image `k`'s rows hold as the test made them.
fn seeded_image(k: u32) -> Vec<f32> {
    rows(|x, y| image_depth(k, x, y))
}

/// The texture object behind name `tex` of the current context.
fn with_texture<R>(tex: GLuint, f: impl FnOnce(&context::GlTexture) -> R) -> R {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Texture, tex).expect("a texture name");
    f(c.texture_object(slot).expect("a texture object"))
}

/// The owned D24S8 layout of the depth texture `tex` of `kind` (`None`: 2D).
fn owned_layout(kind: Option<Layered>) -> owned::Layout {
    let (k, layers) = match kind {
        None => (OwnedKind::Tex2D, 1),
        Some(Layered::Cube) => (OwnedKind::Cube, 6),
        Some(Layered::Array) => (OwnedKind::Array2D, 3),
    };
    owned::depth_layout(k, SIDE, SIDE, layers, 1).expect("an owned depth layout")
}

/// The owned resource of `tex` as bytes: the texture is stored as the owned
/// D24S8 layout says, not as the GL core's linear chain.
fn storage<R>(tex: GLuint, kind: Option<Layered>, f: impl FnOnce(&owned::Layout, &mut [u8]) -> R) -> R {
    let layout = owned_layout(kind);
    with_texture(tex, |t| {
        assert!(t.mem.size >= layout.bytes as usize, "the texture holds the owned layout's bytes");
        // SAFETY: the texture's host allocation, `mem.size` bytes, read and
        // written only by this single-threaded test.
        let bytes = unsafe { core::slice::from_raw_parts_mut(t.mem.cpu as *mut u8, t.mem.size) };
        f(&layout, bytes)
    })
}

/// The depth of the texel (x, y) of image `layer` of level 0, read from the
/// owned resource: faces or layers are the layout's layers.
fn texel(tex: GLuint, kind: Option<Layered>, layer: u32, x: u32, y: u32) -> f32 {
    storage(tex, kind, |l, bytes| {
        let mut out = [0u8; 4];
        owned::read_depth_rect(l, bytes, 0, layer, x, y, 1, 1, TexelAspect::Depth, &mut out, 4);
        f32::from_le_bytes(out)
    })
}

/// Image `layer` of `tex` as the owned resource holds it.
fn image(tex: GLuint, kind: Option<Layered>, layer: u32) -> Vec<f32> {
    rows(|x, y| texel(tex, kind, layer, x, y))
}

/// Put image `layer` of `tex` into the owned resource, as a CPU upload that
/// is already tiled would.
fn put_image(tex: GLuint, kind: Option<Layered>, layer: u32, f: impl Fn(u32, u32) -> f32) {
    let src: Vec<u8> = rows(f).iter().flat_map(|v| v.to_le_bytes()).collect();
    storage(tex, kind, |l, bytes| {
        owned::write_depth_rect(l, bytes, 0, layer, 0, 0, SIDE, SIDE, TexelAspect::Depth, &src, SIDE as usize * 4)
    });
}

/// A cube map or 3-layer array of 4x4 depth, image k holding `image_depth(k)`.
fn layered_texture(kind: Layered) -> GLuint {
    let mut tex = 0;
    let s = SIDE as i32;
    // SAFETY: room for one name; no pixels (the texels are written below).
    unsafe {
        glGenTextures(1, &mut tex);
        match kind {
            Layered::Cube => {
                glBindTexture(GL_TEXTURE_CUBE_MAP, tex);
                for face in FACES {
                    glTexImage2D(face, 0, D32F.0 as GLint, s, s, 0, D32F.1, D32F.2, core::ptr::null());
                }
            }
            Layered::Array => {
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                let n = kind.images() as i32;
                glTexImage3D(GL_TEXTURE_2D_ARRAY, 0, D32F.0 as GLint, s, s, n, 0, D32F.1, D32F.2, core::ptr::null());
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "a {kind:?} depth texture");
    for k in 0..kind.images() {
        put_image(tex, Some(kind), k, |x, y| image_depth(k, x, y));
    }
    tex
}

/// A `SIDE` x `SIDE` 2D depth texture holding `image_depth(0)`.
fn depth_texture_2d() -> GLuint {
    let mut tex = 0;
    // SAFETY: room for one name; no pixels.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        let s = SIDE as i32;
        glTexImage2D(GL_TEXTURE_2D, 0, D32F.0 as GLint, s, s, 0, D32F.1, D32F.2, core::ptr::null());
    }
    assert_eq!(err(), GL_NO_ERROR);
    put_image(tex, None, 0, |x, y| image_depth(0, x, y));
    tex
}

/// Equal to within one 24-bit depth step (the upload truncates to 24 bits).
fn assert_same(got: &[f32], want: &[f32], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!((g - w).abs() <= 1.5 / 16_777_215.0, "{what}: texel {i}: {g} want {w}\n got  {got:?}\n want {want:?}");
    }
}

/// A framebuffer with image `k` of `tex` at the depth attachment (the 2D
/// texture itself for `None`) and a 4x4 colour renderbuffer; left bound.
/// (framebuffer, renderbuffer).
fn target(tex: GLuint, kind: Option<Layered>, k: u32) -> (GLuint, GLuint) {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match kind {
            None => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_TEXTURE_2D, tex, 0),
            Some(Layered::Cube) => {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, FACES[k as usize], tex, 0)
            }
            Some(Layered::Array) => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, tex, 0, k as GLint),
        }
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 4, 4);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    (fb, rb)
}

/// A colour clear of the bound framebuffer (`depth`: and a clear of the whole
/// depth plane to that value), kicked and finished.
fn draw(depth: Option<f32>) {
    // SAFETY: plain GL calls.
    unsafe {
        if let Some(d) = depth {
            glClearDepthf(d);
        }
        glClear(GL_COLOR_BUFFER_BIT | if depth.is_some() { GL_DEPTH_BUFFER_BIT } else { 0 });
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

fn release(fbs: &[GLuint], texs: &[GLuint], rbs: &[GLuint]) {
    // SAFETY: names these tests made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(fbs.len() as i32, fbs.as_ptr());
        glDeleteTextures(texs.len() as i32, texs.as_ptr());
        glDeleteRenderbuffers(rbs.len() as i32, rbs.as_ptr());
    }
}

/* ---- 2D and image 0 ------------------------------------------------------ */

/// One texel written by the CPU through GL (`glTexSubImage*`) into image
/// `layer` of `tex`, 0.25 at (1, 1).
fn write_one(tex: GLuint, kind: Option<Layered>, layer: u32) {
    let one = [0.25f32];
    // SAFETY: one float, a 1x1 sub-image inside the level.
    unsafe {
        match kind {
            None => {
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexSubImage2D(GL_TEXTURE_2D, 0, 1, 1, 1, 1, D32F.1, D32F.2, one.as_ptr() as *const c_void);
            }
            Some(Layered::Cube) => {
                glBindTexture(GL_TEXTURE_CUBE_MAP, tex);
                glTexSubImage2D(FACES[layer as usize], 0, 1, 1, 1, 1, D32F.1, D32F.2, one.as_ptr() as *const c_void);
            }
            Some(Layered::Array) => {
                glBindTexture(GL_TEXTURE_2D_ARRAY, tex);
                let z = layer as GLint;
                glTexSubImage3D(
                    GL_TEXTURE_2D_ARRAY,
                    0,
                    1,
                    1,
                    z,
                    1,
                    1,
                    1,
                    D32F.1,
                    D32F.2,
                    one.as_ptr() as *const c_void,
                );
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// `image_depth(k)` with the texel (1, 1) 0.25, as `write_one` leaves it.
fn written_image(k: u32) -> Vec<f32> {
    let mut v = seeded_image(k);
    v[(SIDE + 1) as usize] = 0.25;
    v
}

/// A 2D depth texture drawn into (twice, the second with a whole-depth
/// clear) keeps its texels in the owned resource, and a texel the CPU then
/// writes lands there at once, with nothing to resolve.
#[test]
fn a_2d_depth_texture_keeps_its_texels_in_the_owned_resource() {
    on_gc7000(|| {
        let tex = depth_texture_2d();
        let (fb, rb) = target(tex, None, 0);
        draw(None);
        assert_same(&image(tex, None, 0), &seeded_image(0), "the texels after a colour draw");
        draw(Some(CLEAR_A));
        write_one(tex, None, 0);
        assert_same(&image(tex, None, 0), &written_image(0), "the texture's texels");
        release(&[fb], &[tex], &[rb]);
    });
}

/// A texel the CPU wrote stays in the resource across the draws after it:
/// no stale plane is seeded over it or resolved over it.
#[test]
fn a_cpu_texel_of_a_2d_depth_texture_survives_later_draws() {
    on_gc7000(|| {
        let tex = depth_texture_2d();
        let (fb, rb) = target(tex, None, 0);
        draw(Some(CLEAR_A));
        write_one(tex, None, 0);
        draw(None);
        assert_same(&image(tex, None, 0), &written_image(0), "after the first draw");
        draw(Some(CLEAR_B));
        draw(None);
        assert_same(&image(tex, None, 0), &written_image(0), "after later draws");
        release(&[fb], &[tex], &[rb]);
    });
}

/// Image 0 of a cube or array drawn into, then a CPU read and write of
/// another image: image 0 and every other image keep their own texels.
#[test]
fn image_0_of_a_layered_texture_keeps_its_own_texels() {
    for kind in [Layered::Cube, Layered::Array] {
        on_gc7000(|| {
            let tex = layered_texture(kind);
            let k = Some(kind);
            let (fb, rb) = target(tex, k, 0);
            draw(Some(CLEAR_A));
            for i in 0..kind.images() {
                assert_same(&image(tex, k, i), &seeded_image(i), &format!("{kind:?}: image {i} after the draw"));
            }
            write_one(tex, k, kind.images() - 1);
            assert_same(&image(tex, k, 0), &seeded_image(0), &format!("{kind:?}: image 0"));
            release(&[fb], &[tex], &[rb]);
        });
    }
}

/// A texel the CPU wrote into image 0 of a layered texture lands in image 0
/// and survives the draws after it, as in 2D; the others are not touched.
#[test]
fn a_cpu_texel_of_image_0_of_a_layered_texture_survives_later_draws() {
    for kind in [Layered::Cube, Layered::Array] {
        on_gc7000(|| {
            let tex = layered_texture(kind);
            let k = Some(kind);
            let (fb, rb) = target(tex, k, 0);
            draw(Some(CLEAR_A));
            write_one(tex, k, 0);
            draw(None);
            assert_same(&image(tex, k, 0), &written_image(0), &format!("{kind:?}: image 0"));
            for i in 1..kind.images() {
                assert_same(&image(tex, k, i), &seeded_image(i), &format!("{kind:?}: image {i} untouched"));
            }
            release(&[fb], &[tex], &[rb]);
        });
    }
}

/* ---- switching the attachment between images ----------------------------- */

/// Draw image `a` (a whole clear), then image `b` (`clear`: with a whole
/// clear; else colour only), then `b` again, with a CPU write into an image
/// outside {a, b} between: every image keeps its own depth throughout, the
/// written texel lands in its image only.
fn switch_case(kind: Layered, a: u32, b: u32, clear: bool) {
    on_gc7000(|| {
        let what = format!("{kind:?} {a} -> {b} (clear {clear})");
        let k = Some(kind);
        let tex = layered_texture(kind);
        let all = |when: &str, other: Option<u32>| {
            for i in 0..kind.images() {
                let want = if Some(i) == other { written_image(i) } else { seeded_image(i) };
                assert_same(&image(tex, k, i), &want, &format!("{what}: image {i} {when}"));
            }
        };
        let (fa, ra) = target(tex, k, a);
        draw(Some(CLEAR_A));
        all("after the first draw", None);
        let (fb, rb) = target(tex, k, b);
        draw(clear.then_some(CLEAR_B));
        all("after the switch", None);
        draw(Some(CLEAR_C));
        let other = (0..kind.images()).rev().find(|i| *i != a && *i != b).unwrap();
        write_one(tex, k, other);
        draw(None);
        all("after a CPU write elsewhere", Some(other));
        release(&[fa, fb], &[tex], &[ra, rb]);
    });
}

/// Cube face +X drawn, then -X: each face keeps its depth.
#[test]
fn drawing_face_1_after_face_0_keeps_both_faces() {
    switch_case(Layered::Cube, 0, 1, false);
}

/// The same for array layers 0 and 2 (layer 1 between them is not touched).
#[test]
fn drawing_layer_2_after_layer_0_keeps_all_layers() {
    switch_case(Layered::Array, 0, 2, false);
}

/// A switch draw that clears the whole depth leaves every image as it was
/// (the clear itself is not executed on the host rig).
#[test]
fn a_whole_depth_clear_on_the_switch_draw_keeps_the_images() {
    switch_case(Layered::Cube, 0, 1, true);
    switch_case(Layered::Array, 0, 2, true);
}

/// Switching between faces other than 0 (+Y, then -Z).
#[test]
fn a_switch_between_faces_other_than_0_leaves_face_0_alone() {
    switch_case(Layered::Cube, 2, 5, false);
}

/// Switching back: face 0, face 1, face 0 again; the three draws leave all
/// faces as they were.
#[test]
fn switching_back_keeps_every_face() {
    on_gc7000(|| {
        let kind = Layered::Cube;
        let k = Some(kind);
        let tex = layered_texture(kind);
        let (f0, r0) = target(tex, k, 0);
        draw(Some(CLEAR_A));
        let (f1, r1) = target(tex, k, 1);
        draw(Some(CLEAR_B));
        // SAFETY: plain GL call.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, f0) };
        draw(None);
        for i in 0..kind.images() {
            assert_same(&image(tex, k, i), &seeded_image(i), &format!("face {i} after switching back"));
        }
        release(&[f0, f1], &[tex], &[r0, r1]);
    });
}
