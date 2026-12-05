// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The REAL Mali (Valhall G610) back end on the host, for the depth/stencil
//! blit tests (tests/es3_blit_ds_mali.rs, es3_blit_ds_layers_mali.rs,
//! es3_blit_ds_window_mali.rs; mali-ds-write).
//!
//! `yakogl_backend_mali` over a mock OSAL that answers the T6's GPU and
//! tiler heap (as tests/es3_msaa_mali.rs's rig does) and whose submit runs
//! nothing: no frame executes, so a plane holds what the CPU put there. The
//! blit tests draw nothing; their planes are made the way the GL core makes
//! a blit destination's: a whole depth or stencil clear (no frame: the plane
//! holds the clear only), then [`keep_plane`] writes the picture through the
//! Mali's own `ds_write`, and [`kept_plane`] reads it back through its
//! `depth_resolve` / `stencil_resolve`. The table the GL core calls has the
//! same three entries wrapped to record each call the GL core makes
//! ([`writes`], [`resolves`]); the rig's own reads and writes go to the
//! entries directly and are not recorded.
//!
//! A depth goes through the 24-bit words of the Mali's D24S8 buffer, so a
//! depth read back may be one 24-bit step off what was written
//! ([`assert_depth_eq`]).

/* each test file uses part of the rig */
#![allow(dead_code)]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use yakogl::backend::{self, DS_PLANE_DEPTH, DS_PLANE_STENCIL};
use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::glBindFramebuffer;
use yakogl::gl::state::{glClear, glClearDepthf, glClearStencil, glFinish, glGetError, glGetIntegerv};
use yakogl::gl::types::*;
use yakogl::mali::backend::{mali_depth_resolve, mali_ds_write, mali_init, mali_stencil_resolve};
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/// One 24-bit depth step.
pub const D24_STEP: f32 = 1.0 / 16_777_215.0;

static FENCES: AtomicI64 = AtomicI64::new(0);

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let p = Box::leak(vec![0u64; size.div_ceil(8).max(1)].into_boxed_slice()).as_mut_ptr() as *mut u8;
    // SAFETY: the caller passes a writable descriptor.
    unsafe {
        *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void }
    };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}
/// Nothing runs: a kick is a fence, done at once.
unsafe extern "C" fn m_submit(_kick: *const c_void, _len: usize) -> i64 {
    FENCES.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCES.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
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
/// The library only calls the log hook as `log("%s", line)`.
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: a NUL-terminated line.
    eprintln!("osal log: {}", unsafe { core::ffi::CStr::from_ptr(line) }.to_string_lossy());
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: see `m_log`: a two-pointer function has the variadic one's
    // calling convention for these arguments.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(m_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// A `ds_write` the GL core made with a non-empty rectangle:
/// (id, plane, x, y, w, h, pitch).
pub type Write = (u32, u32, u32, u32, u32, u32, u32);
static WRITES: Mutex<Vec<Write>> = Mutex::new(Vec::new());
/// A resolve the GL core asked for: (id, w, h, pitch).
static RESOLVES: Mutex<Vec<(u32, u32, u32, u32)>> = Mutex::new(Vec::new());
/// The size of each plane [`keep_plane`] made, by (id, plane).
static SIZES: Mutex<BTreeMap<(u32, u32), (u32, u32)>> = Mutex::new(BTreeMap::new());

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn w_ds_write(
    id: u32,
    plane: u32,
    src: *const c_void,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    pitch: u32,
) -> i32 {
    if w != 0 && h != 0 {
        WRITES.lock().unwrap_or_else(|e| e.into_inner()).push((id, plane, x, y, w, h, pitch));
    }
    // SAFETY: the GL core's contract, passed on.
    unsafe { mali_ds_write(id, plane, src, x, y, w, h, pitch) }
}
unsafe extern "C" fn w_depth_resolve(id: u32, dst: *mut f32, w: u32, h: u32, pitch: u32) -> i32 {
    RESOLVES.lock().unwrap_or_else(|e| e.into_inner()).push((id, w, h, pitch));
    // SAFETY: the GL core's contract, passed on.
    unsafe { mali_depth_resolve(id, dst, w, h, pitch) }
}
unsafe extern "C" fn w_stencil_resolve(id: u32, dst: *mut u8, w: u32, h: u32, pitch: u32) -> i32 {
    RESOLVES.lock().unwrap_or_else(|e| e.into_inner()).push((id, w, h, pitch));
    // SAFETY: the GL core's contract, passed on.
    unsafe { mali_stencil_resolve(id, dst, w, h, pitch) }
}

/// Install the OSAL and the Mali's table (its three plane entries wrapped)
/// and bring the Mali up; then make the `w` x `h` context.
///
/// # Safety
/// Once per process, before any other GL call; the caller serialises.
pub unsafe fn install(w: u32, h: u32) {
    // SAFETY: the caller's contract; the table copy is leaked, so it
    // outlives every call through it.
    unsafe {
        osal_set_ops(&OSAL);
        let mut t = core::ptr::read(&yakogl::mali::backend::yakogl_backend_mali);
        t.ds_write = Some(w_ds_write);
        t.depth_resolve = Some(w_depth_resolve);
        t.stencil_resolve = Some(w_stencil_resolve);
        backend::g_backend = Box::leak(Box::new(t));
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(mali_init(), 0);
        assert!(!yakogl::gl::context::gl_context_create(w, h).is_null());
    }
}

/// Forget the calls recorded so far.
pub fn reset() {
    WRITES.lock().unwrap_or_else(|e| e.into_inner()).clear();
    RESOLVES.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// The `ds_write`s of the GL core since [`reset`].
pub fn writes() -> Vec<Write> {
    WRITES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The resolves the GL core asked for since [`reset`].
pub fn resolves() -> Vec<(u32, u32, u32, u32)> {
    RESOLVES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The Mali's empty-rectangle answer for plane `plane` of `id`: 0 when it
/// holds the plane (drawn or cleared), 1 when nothing does.
pub fn probe(id: u32, plane: u32) -> i32 {
    let z = 0u32;
    // SAFETY: an empty rectangle reads nothing.
    unsafe { mali_ds_write(id, plane, &z as *const u32 as *const c_void, 0, 0, 0, 0, 0) }
}

fn binding(pname: GLenum) -> GLuint {
    let mut v = 0;
    // SAFETY: one integer.
    unsafe { glGetIntegerv(pname, &mut v) };
    v as GLuint
}

/// Make plane `plane` (depth or stencil) of object `id`, attached to
/// framebuffer `fb` (0: the window), `w` x `h`, pixel (x, y) being `f(x, y)`
/// (a depth float's bits, or a stencil byte) in the Mali's row order (the
/// window's memory rows). A plane the Mali holds nothing of is first cleared
/// through `fb` (that plane only, carried out at once); then the whole
/// picture goes in through the Mali's `ds_write`. The bindings are kept.
pub fn keep_plane(fb: GLuint, id: u32, plane: u32, w: u32, h: u32, f: impl Fn(u32, u32) -> u32) {
    if probe(id, plane) != 0 {
        let (read, draw) = (binding(GL_READ_FRAMEBUFFER_BINDING), binding(GL_DRAW_FRAMEBUFFER_BINDING));
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glClearDepthf(1.0);
            glClearStencil(0);
            glClear(if plane == DS_PLANE_DEPTH { GL_DEPTH_BUFFER_BIT } else { GL_STENCIL_BUFFER_BIT });
            glFinish();
            assert_eq!(glGetError(), GL_NO_ERROR, "the clear that makes the plane");
            glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw);
        }
        assert_eq!(probe(id, plane), 0, "the Mali holds the cleared plane of 0x{id:x}");
    }
    let px: Vec<u32> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect();
    let rc = if plane == DS_PLANE_DEPTH {
        let v: Vec<f32> = px.iter().map(|&b| f32::from_bits(b)).collect();
        // SAFETY: `h` rows of `w` floats.
        unsafe { mali_ds_write(id, plane, v.as_ptr() as *const c_void, 0, 0, w, h, w) }
    } else {
        let v: Vec<u8> = px.iter().map(|&b| b as u8).collect();
        // SAFETY: `h` rows of `w` bytes.
        unsafe { mali_ds_write(id, plane, v.as_ptr() as *const c_void, 0, 0, w, h, w) }
    };
    assert_eq!(rc, 0, "the picture goes into plane {plane} of 0x{id:x}");
    SIZES.lock().unwrap_or_else(|e| e.into_inner()).insert((id, plane), (w, h));
}

/// Plane `plane` of object `id` as the Mali holds it, at the size
/// [`keep_plane`] made it: a depth float's bits, or a stencil byte, a pixel.
pub fn kept_plane(id: u32, plane: u32) -> Vec<u32> {
    let (w, h) = *SIZES.lock().unwrap_or_else(|e| e.into_inner()).get(&(id, plane)).expect("a kept plane");
    kept_plane_of(id, plane, w, h)
}

/// [`kept_plane`] at a size of the caller's.
pub fn kept_plane_of(id: u32, plane: u32, w: u32, h: u32) -> Vec<u32> {
    let n = (w * h) as usize;
    if plane == DS_PLANE_STENCIL {
        let mut v = vec![0u8; n];
        // SAFETY: `h` rows of `w` bytes.
        let rc = unsafe { mali_stencil_resolve(id, v.as_mut_ptr(), w, h, w) };
        assert_eq!(rc, 0, "the Mali holds the stencil of 0x{id:x}");
        v.into_iter().map(u32::from).collect()
    } else {
        let mut v = vec![0f32; n];
        // SAFETY: `h` rows of `w` floats.
        let rc = unsafe { mali_depth_resolve(id, v.as_mut_ptr(), w, h, w) };
        assert_eq!(rc, 0, "the Mali holds the depth of 0x{id:x}");
        v.into_iter().map(f32::to_bits).collect()
    }
}

/// Depths equal to within one 24-bit step, pixel by pixel.
#[track_caller]
pub fn assert_depth_eq(got: &[f32], want: &[f32], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: the size");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!((g - w).abs() <= D24_STEP, "{what}: depth {i}: {g} want {w}");
    }
}
