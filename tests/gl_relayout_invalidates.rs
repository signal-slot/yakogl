// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A texture re-layout of linear storage invalidates the CPU cache before it
//! copies a kept level (issue #24). The GL core copies the kept levels of a
//! re-laid texture on the CPU. A level the GPU rendered is in memory, and on
//! a platform that is not cache-coherent the CPU's view of it is stale until
//! it is invalidated, whether or not the render was waited for.
//!
//! The Mali's back end (its textures are the GL core's linear chain) over a
//! stand-in OSAL that keeps two copies of every allocation, as
//! src/gl/testutil.rs does: the CPU view, which the `cpu` pointer maps, and
//! the device memory. `cache_flush` copies the first to the second,
//! `cache_invd` the second to the first. A kick runs when it is waited for,
//! and the "rendered" texels appear in the device memory only.
//!
//! The re-layouts: glTexImage2D of level 0 and of a level above it, the NPOT
//! chain grown for a level above 0, and glTexImage3D (3D; its level is
//! written into the device memory directly, as the Mali attaches none there).
//!
//! HOST-ONLY: no Mali frame runs; no board was used.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test gl_relayout_invalidates
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "gpu-mali", feature = "shaderc-online", not(feature = "report-es2")))]

use core::ffi::c_void;
use std::collections::BTreeMap;
use std::sync::{Mutex, Once};
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlTexture};
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::mali::backend::{mali_init, yakogl_backend_mali};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/// The texels uploaded, and the ones the render writes.
const UPLOADED: u8 = 33;
const RENDERED: u8 = 99;

/* ---- the stand-in OSAL ---------------------------------------------------- */

struct Alloc {
    /// What the `cpu` pointer maps.
    cpu: Box<[u64]>,
    /// What the GPU reads and writes.
    dev: Box<[u64]>,
}

/// A render the GPU has not done yet: it writes [`RENDERED`] over `len` bytes
/// of the device memory at `gpu + off` when the CPU waits for `fence`.
struct Render {
    fence: i64,
    gpu: u64,
    off: usize,
    len: usize,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    bump: u64,
    submitted: i64,
    completed: i64,
    renders: Vec<Render>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
/// Serialises the tests: one context, and process-global tables.
static SERIAL: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    if size == 0 || size > 1 << 30 {
        return -12;
    }
    with_platform(|p| {
        let mut cpu = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let dev = cpu.clone();
        p.bump += (size as u64).div_ceil(4096) * 4096;
        let gpu = 0x80_0000_0000 + p.bump;
        let ptr = cpu.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu: ptr, gpu, phys: gpu, size, impl_: ptr } };
        p.allocs.insert(gpu, Alloc { cpu, dev });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes a live descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}

/// Copy `n` bytes at `cpu` of the allocation holding them, CPU view to device
/// memory (`to_device`) or back.
fn cache(cpu: *mut c_void, n: usize, to_device: bool) {
    with_platform(|p| {
        let at = cpu as usize;
        let Some(a) = p.allocs.values_mut().find(|a| {
            let base = a.cpu.as_ptr() as usize;
            at >= base && at + n <= base + a.cpu.len() * 8
        }) else {
            return;
        };
        let off = at - a.cpu.as_ptr() as usize;
        let (view, dev) = (a.cpu.as_mut_ptr() as *mut u8, a.dev.as_mut_ptr() as *mut u8);
        let (src, dst) = if to_device { (view, dev) } else { (dev, view) };
        // SAFETY: `off + n` lies inside both copies (checked above).
        unsafe { core::ptr::copy_nonoverlapping(src.add(off), dst.add(off), n) };
    });
}

unsafe extern "C" fn p_flush(cpu: *mut c_void, n: usize) {
    cache(cpu, n, true);
}

unsafe extern "C" fn p_invd(cpu: *mut c_void, n: usize) {
    cache(cpu, n, false);
}

unsafe extern "C" fn p_init(_arg: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
    with_platform(|p| {
        p.submitted += 1;
        p.submitted
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.completed = p.completed.max(fence);
        let done = p.completed;
        let (now, later): (Vec<Render>, Vec<Render>) =
            core::mem::take(&mut p.renders).into_iter().partition(|r| r.fence <= done);
        p.renders = later;
        for r in now {
            /* storage freed meanwhile takes no texels */
            if let Some(a) = p.allocs.get_mut(&r.gpu) {
                assert!(r.off + r.len <= a.dev.len() * 8, "the level lies in its storage");
                // SAFETY: inside the allocation, checked above.
                unsafe { core::ptr::write_bytes((a.dev.as_mut_ptr() as *mut u8).add(r.off), RENDERED, r.len) };
            }
        }
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed)
}

/// The T6's GPU and tiler heap (tests/common/mali_ds_rig.rs).
unsafe extern "C" fn p_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    const HEAP: OsalMaliHeap =
        OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };
    // SAFETY: the caller's buffer of `sz` bytes.
    unsafe {
        match what {
            OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => {
                *out.cast::<OsalMaliGpu>() = OsalMaliGpu::T6
            }
            OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => {
                *out.cast::<OsalMaliHeap>() = HEAP
            }
            _ => return -ENOTSUP,
        }
    }
    0
}

static OSAL: OsalOps = OsalOps {
    init: Some(p_init),
    shutdown: None,
    gpu_alloc: Some(p_gpu_alloc),
    gpu_free: Some(p_gpu_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(p_flush),
    cache_invd: Some(p_invd),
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

/// Run `case` with the Mali up on the stand-in OSAL, one context for the file.
fn on_mali(case: impl FnOnce()) {
    let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: once, before any other GL call; the guard serialises the tests.
    ONCE.call_once(|| unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl_backend_mali;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(mali_init(), 0);
        assert!(!context::gl_context_create(64, 64).is_null());
    });
    case();
}

/* ---- the texture ---------------------------------------------------------- */

/// A level's size; the depth of a 2D texture is 1.
type Size = (u32, u32, u32);

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
}

/// glTexImage2D / glTexImage3D of level `l`, every byte [`UPLOADED`].
fn define(target: GLenum, l: u32, (w, h, d): Size) {
    let img = vec![UPLOADED; (w * h * d * 4) as usize];
    let (l, w, h, d) = (l as GLint, w as GLsizei, h as GLsizei, d as GLsizei);
    let (internal, p) = (GL_RGBA8 as GLint, img.as_ptr().cast());
    // SAFETY: plain GL calls; `img` holds the level's texels.
    unsafe {
        if target == GL_TEXTURE_3D {
            glTexImage3D(target, l, internal, w, h, d, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        } else {
            glTexImage2D(target, l, internal, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        }
    }
    no_error("glTexImage");
}

fn live(name: GLuint) -> &'static GlTexture {
    &context::current().expect("a current context").objs_ref().textures[name as usize]
}

/// A framebuffer with layer 0 of level `l` attached, left bound.
fn attach(target: GLenum, name: GLuint, l: u32) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        if target == GL_TEXTURE_3D {
            glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, name, l as GLint, 0);
        } else {
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, target, name, l as GLint);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    fb
}

/// Render into level `l` and glFlush: the kick is submitted, and its texels
/// appear in the device memory when it is waited for.
fn render_and_flush(target: GLenum, name: GLuint, l: u32) {
    let fb = attach(target, name, l);
    let before = with_platform(|p| p.submitted);
    // SAFETY: plain GL calls.
    unsafe {
        let c = f32::from(RENDERED) / 255.0;
        glClearColor(c, c, c, c);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    no_error("render");
    let t = live(name);
    let off = t.level_off[l as usize] as usize;
    let end = t.level_off.get(l as usize + 1).map(|&o| o as usize).filter(|&o| o > off).unwrap_or(t.mem.size);
    with_platform(|p| {
        assert!(p.submitted > before, "glFlush submitted the render");
        assert!(p.completed < p.submitted, "the render is pending");
        p.renders.push(Render { fence: p.submitted, gpu: t.mem.gpu, off, len: end - off });
    });
}

/// The GPU writes level `l` without a kick to wait for: [`RENDERED`] into the
/// device memory, for a level the back end does not attach.
fn write_by_the_gpu(name: GLuint, l: u32) {
    let t = live(name);
    let off = t.level_off[l as usize] as usize;
    let end = t.level_off.get(l as usize + 1).map(|&o| o as usize).filter(|&o| o > off).unwrap_or(t.mem.size);
    with_platform(|p| {
        let a = p.allocs.get_mut(&t.mem.gpu).expect("the texture's storage");
        assert!(end <= a.dev.len() * 8, "the level lies in its storage");
        // SAFETY: inside the allocation, checked above.
        unsafe { core::ptr::write_bytes((a.dev.as_mut_ptr() as *mut u8).add(off), RENDERED, end - off) };
    });
}

/// The first texel of level `l`, read back.
fn first_texel(target: GLenum, name: GLuint, l: u32) -> [u8; 4] {
    let fb = attach(target, name, l);
    let mut out = [0u8; 4];
    // SAFETY: plain GL calls; `out` holds one RGBA8 pixel.
    unsafe {
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr().cast());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    no_error("glReadPixels");
    out
}

/// Level `rendered.0` is defined and then written by the GPU (rendered into
/// and flushed; a 3D texture's level, which the Mali does not attach before
/// level 0, is written directly); level `then.0` defined at `then.1` lays the
/// texture out again and keeps it: it reads back as the GPU wrote it.
fn keeps_the_render(target: GLenum, rendered: (u32, Size), then: (u32, Size)) {
    on_mali(|| {
        let mut name = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(target, name);
        }
        define(target, rendered.0, rendered.1);
        if target == GL_TEXTURE_3D {
            write_by_the_gpu(name, rendered.0);
        } else {
            render_and_flush(target, name, rendered.0);
        }
        let shape = |t: &GlTexture| (t.width, t.height, t.layers, t.chain_levels);
        let old = shape(live(name));
        define(target, then.0, then.1);
        assert_ne!(shape(live(name)), old, "the texture was laid out again");
        assert!(live(name).level_defined >> rendered.0 & 1 != 0, "level {} is kept", rendered.0);
        if target == GL_TEXTURE_3D {
            /* not attachable: the first texel of the CPU view, which the copy wrote */
            let t = live(name);
            let off = t.level_off[rendered.0 as usize] as usize;
            assert!(off + 4 <= t.mem.size);
            // SAFETY: inside the allocation's CPU view, checked above.
            let got = unsafe { core::ptr::read((t.mem.cpu as *const u8).add(off).cast::<[u8; 4]>()) };
            assert_eq!(got, [RENDERED; 4], "the kept level {}", rendered.0);
        } else {
            assert_eq!(first_texel(target, name, rendered.0), [RENDERED; 4], "the kept level {}", rendered.0);
        }
        // SAFETY: the name made above.
        unsafe { glDeleteTextures(1, &name) };
        no_error("glDeleteTextures");
    });
}

/* Level 3 at 4x1 implies a 32x8 chain; level 1 of a 3D texture at 4x4x4 an
 * 8x8x8 one. */
const LEVEL_3: (u32, Size) = (3, (4, 1, 1));

#[test]
fn a_level_above_0_relayout_keeps_the_render() {
    /* 32x4: level 3 stays 4x1 */
    keeps_the_render(GL_TEXTURE_2D, LEVEL_3, (2, (8, 1, 1)));
}

#[test]
fn a_level_0_relayout_keeps_the_render() {
    keeps_the_render(GL_TEXTURE_2D, LEVEL_3, (0, (32, 4, 1)));
}

#[test]
fn a_grown_npot_chain_keeps_the_render() {
    keeps_the_render(GL_TEXTURE_2D, (0, (12, 20, 1)), (1, (6, 10, 1)));
}

#[test]
fn a_3d_relayout_keeps_the_render() {
    /* 9x8x8: level 1 stays 4x4x4 */
    keeps_the_render(GL_TEXTURE_3D, (1, (4, 4, 4)), (0, (9, 8, 8)));
}
