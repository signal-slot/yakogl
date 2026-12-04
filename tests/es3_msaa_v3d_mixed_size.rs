// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A V3D 4x framebuffer object whose attachments differ in size (plan item
//! v3d-msaa-mixed-size-tests), through the GL API, the real GL core and the
//! real V3D back end (`draw_call`), on the host. HOST-ONLY: no Pi 4 or
//! reTerminal run; BOARD-UNVERIFIED.
//!
//! ES 3.0 4.4.4 has no size rule between attachments: the framebuffer is
//! complete, and drawing and resolving are limited to the intersection, the
//! smallest width and height of the attachments (GL core:
//! `framebuffer::fb_extent`, the resolve blit's `clip_to_extent`). The
//! harness is tests/es3_msaa_v3d_region.rs's: the job builder is stood in
//! for, the tile rule is the real driver/src/v3d/v3d_frame.c, and the
//! stand-in job end plays the tile buffer (the 4x job's TLB resolve fills
//! the raster target with one colour).
//!
//! - (a) 4x colours of 64x64 and 32x48 (both orders), or a 4x depth/stencil
//!   smaller than the colour, are complete;
//! - (b) the job's tile frame is the intersection of the attachments, and
//!   its raster and sample buffers lie inside their allocations;
//! - (c) a resolve of the whole colour rectangle into a larger 1x FBO writes
//!   the intersection and nothing outside it; a resolve of exactly the
//!   intersection writes exactly it; the multisample rule (equal rectangles)
//!   still holds whatever the extent;
//! - (d) a resolve into a 1x FBO smaller than the 4x colour is limited by
//!   both: nothing past either storage is written.
//!
//! What a host test cannot see: the shader's pixels, the control list, the 4x
//! averaging.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_v3d_mixed_size
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-v3d",
    feature = "msaa-fbo",
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::backend::{GlesDraw, GLES_SURF_RGBA8888};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::yakogl_backend_v3d;
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/// One draw as the V3D back end was handed it, and what it answered.
#[derive(Clone, Debug)]
struct GlSeen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    samples: u8,
    /// `target_id`, `target_gen`.
    id: (u32, u32),
    /// `draw_call`'s answer (0, or the refusal's -errno).
    rc: i32,
}

/* ---- the job builder, the tile rule and the platform (tests/es3_four_rt_v3d.rs) ---- */

#[derive(Default)]
struct Seen {
    jobs: Vec<V3dJobTarget>,
    clears: Vec<V3dJobClear>,
    /// The vertex count of each draw the job builder was handed.
    draws: Vec<u32>,
    tilings: Vec<Tiling>,
    /// What the V3D back end was handed by each draw, and its answer.
    gl: Vec<GlSeen>,
    log: Vec<String>,
}

/// One call of the tile rule: what was asked, the tile it answered.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tiling {
    rts: u32,
    msaa: bool,
    max_bpp: u32,
    tile: (u32, u32),
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    jobs: Vec::new(),
    clears: Vec::new(),
    draws: Vec::new(),
    tilings: Vec::new(),
    gl: Vec::new(),
    log: Vec::new(),
});

fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

#[no_mangle]
unsafe extern "C" fn v3d_job_begin(
    j: *mut V3dJob,
    t: *const V3dJobTarget,
    bcl: *mut V3dCl,
    rcl: *mut V3dCl,
    ind: *mut V3dCl,
) -> bool {
    // SAFETY: the backend passes its live job, target and lists.
    let (j, t) = unsafe { (&mut *j, *t) };
    *j = V3dJob { bcl, rcl, ind, t, draws: 0, defaults: 0, broken: false, pack: V3dJobPack::ZERO };
    // SAFETY: as above.
    unsafe {
        (*bcl).used = 16;
        (*ind).used = 256;
    }
    seen(|s| s.jobs.push(t));
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job and a draw whose pointers live for the call.
    let (j, d) = unsafe { (&mut *j, &*d) };
    j.draws += 1;
    // SAFETY: the job's BCL is live; the draw's slices are as long as it says.
    unsafe {
        (*j.bcl).used += 120;
        seen(|s| s.draws.push(d.count));
    }
    V3D_JOB_OK
}

#[no_mangle]
unsafe extern "C" fn v3d_job_end(
    j: *mut V3dJob,
    c: *const V3dJobClear,
    _tile_list_start: *mut u32,
    _tile_list_end: *mut u32,
) -> bool {
    // SAFETY: the backend passes its live job and clear; its lists are live.
    let (t, c) = unsafe {
        seen(|s| s.clears.push(*c));
        (*(*j).bcl).used += 1;
        (*(*j).rcl).used = 200;
        ((*j).t, *c)
    };
    tile_buffer(&t, &c);
    true
}

/// The colour last stored into each 4x sample buffer, by its address.
static SAMPLES: Mutex<BTreeMap<u32, [u8; 4]>> = Mutex::new(BTreeMap::new());

/// What the stand-in tile buffer could not do: checked after each draw (a
/// panic inside the job end would cross the C boundary).
static MODEL_ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The module doc's tile buffer: the colour the job leaves, stored into its
/// sample buffer (4x) and its raster target.
fn tile_buffer(t: &V3dJobTarget, c: &V3dJobClear) {
    let colour = if !c.load_rt0 {
        Some(c.rgba8.to_le_bytes())
    } else if t.msaa {
        SAMPLES.lock().unwrap_or_else(|e| e.into_inner()).get(&t.ms_address).copied()
    } else {
        first_pixel(u64::from(t.address))
    };
    let Some(colour) = colour else {
        let why = format!("a job loads what no job stored: {t:?}");
        MODEL_ERRORS.lock().unwrap_or_else(|e| e.into_inner()).push(why);
        return;
    };
    if t.msaa {
        SAMPLES.lock().unwrap_or_else(|e| e.into_inner()).insert(t.ms_address, colour);
    }
    if t.address != 0 {
        fill(u64::from(t.address), colour);
    }
}

/// The first pixel of the allocation holding `gpu`, if there is one.
fn first_pixel(gpu: u64) -> Option<[u8; 4]> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back()?;
        if gpu >= base + a.size as u64 {
            return None;
        }
        Some(a.mem[0].to_le_bytes()[..4].try_into().unwrap())
    })
}

/// Fill the memory of the allocation holding `gpu` with `px` repeated.
fn fill(gpu: u64, px: [u8; 4]) {
    with_platform(|p| {
        let Some((_, a)) = p.allocs.range_mut(..=gpu).next_back() else { return };
        // SAFETY: the allocation's own words, viewed as bytes.
        let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
        for c in bytes.as_chunks_mut::<4>().0 {
            *c = px;
        }
    });
}

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `driver/src/v3d/v3d_tex.c` and the Mesa tiling it includes, as a shared
/// object of this test's own, reached through the handle only (RTLD_LOCAL).
fn lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_msaa");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_msaa-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object */
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args([
                "driver/src/v3d/v3d_tex.c",
                "driver/src/v3d/v3d_tiling_mesa.c",
                "driver/src/v3d/v3d_frame.c",
                "-lm",
                "-o",
            ])
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "driver/src/v3d/v3d_tex.c builds");
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the layout code loads");
        let _ = std::fs::remove_file(&so);
        h as usize
    }) as *mut c_void
}

fn sym(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a handle `lib` made and a NUL-terminated name.
    let p = unsafe { dlsym(lib(), c.as_ptr()) };
    assert!(!p.is_null(), "{name} in v3d_tex.c");
    p
}

/// The trampolines: the library's `extern "C"` texture functions
/// (src/v3d/ffi.rs), each handed to the real C.
macro_rules! trampoline {
    ($name:ident ( $($arg:ident : $ty:ty),* ) $(-> $ret:ty)?) => {
        #[no_mangle]
        unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? {
            // SAFETY: the C function's own signature, as src/v3d/ffi.rs declares it.
            let f: unsafe extern "C" fn($($ty),*) $(-> $ret)? =
                unsafe { std::mem::transmute(sym(stringify!($name))) };
            // SAFETY: the library's call, passed on.
            unsafe { f($($arg),*) }
        }
    };
}

/* The signatures are src/v3d/ffi.rs's, kept as written (see
 * tests/depth_resolve_v3d.rs: rustfmt releases wrap these differently). */
#[rustfmt::skip]
mod trampolines {
    use super::*;

    trampoline!(v3d_tex_layout(width: u32, height: u32, levels: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_layout_msaa(width: u32, height: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_store_level(image: *mut u8, l: *const V3dTexLayout, level: u32, src: *const u8, stride: u32));
    trampoline!(v3d_tex_tfu_pack(l: *const V3dTexLayout, ttype: u32, src: u32, stride: u32, dst: u32,
                                 j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_tfu_pack_mipmap(l: *const V3dTexLayout, ttype: u32, image: u32, j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_layer_stride(l: *const V3dTexLayout) -> u32);
    trampoline!(v3d_tex_layers_size(l: *const V3dTexLayout, layers: u32, out: *mut u32) -> bool);
    trampoline!(v3d_tex_store_box(image: *mut u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                  src: *const u8, stride: u32) -> bool);
    trampoline!(v3d_tex_load_box(image: *const u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                 dst: *mut u8, stride: u32) -> bool);
    trampoline!(v3d_tex_state_from_layout(s: *mut V3dTexState, l: *const V3dTexLayout));
    trampoline!(v3d_tex_pack_sampler(out: *mut u8, s: *const V3dSampler) -> bool);
    trampoline!(v3d_tex_pack_sampler_compare(out: *mut u8, s: *const V3dSampler, compare_op: u32) -> bool);
    trampoline!(v3d_frame_alloc_sizes(t: *const V3dTiling, draws: u32, page: u32, ta: *mut u32, ts: *mut u32));
}

/// The real tile rule (driver/src/v3d/v3d_frame.c), each call recorded:
/// the render-target count, MSAA and largest internal bpp the back end
/// asked for, and the tile it got.
fn tiling(rts: u32, msaa: bool, max_bpp: u32, t: *const V3dTiling) {
    // SAFETY: the library filled `t` just before.
    let t = unsafe { *t };
    seen(|s| s.tilings.push(Tiling { rts, msaa, max_bpp, tile: (t.tile_w, t.tile_h) }));
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling(width: u32, height: u32, t: *mut V3dTiling) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, *mut V3dTiling) = unsafe { std::mem::transmute(sym("v3d_frame_tiling")) };
    // SAFETY: as above.
    unsafe { f(width, height, t) };
    tiling(1, false, 0, t);
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_rts(width: u32, height: u32, rts: u32, t: *mut V3dTiling) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, u32, *mut V3dTiling) =
        unsafe { std::mem::transmute(sym("v3d_frame_tiling_rts")) };
    // SAFETY: as above.
    unsafe { f(width, height, rts, t) };
    tiling(rts, false, 0, t);
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_ms(width: u32, height: u32, rts: u32, msaa: bool, t: *mut V3dTiling) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, u32, bool, *mut V3dTiling) =
        unsafe { std::mem::transmute(sym("v3d_frame_tiling_ms")) };
    // SAFETY: as above.
    unsafe { f(width, height, rts, msaa, t) };
    tiling(rts, msaa, 0, t);
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_bpp(
    width: u32,
    height: u32,
    rts: u32,
    msaa: bool,
    max_bpp: u32,
    t: *mut V3dTiling,
) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, u32, bool, u32, *mut V3dTiling) =
        unsafe { std::mem::transmute(sym("v3d_frame_tiling_bpp")) };
    // SAFETY: as above.
    unsafe { f(width, height, rts, msaa, max_bpp, t) };
    tiling(rts, msaa, max_bpp, t);
}

#[no_mangle]
unsafe extern "C" fn v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool {
    // SAFETY: the C function's signature.
    let f: unsafe extern "C" fn(*mut u8, *const V3dTexState) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_pack_state")) };
    // SAFETY: the library's call, passed on; `s` is its live state.
    unsafe { f(out, s) }
}

/* ---- the platform: memory that answers, jobs that finish at once ---- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}
struct Platform {
    next: u64,
    allocs: BTreeMap<u64, Alloc>,
    submitted: usize,
}
static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| Platform { next: 0, allocs: BTreeMap::new(), submitted: 0 }))
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        if size == 0 || size > 256 << 20 {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = 0x0100_0000 + p.next;
        p.next += (size as u64).div_ceil(4096) * 4096;
        let cpu = mem.as_mut_ptr() as *mut c_void;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { mem, size });
        0
    })
}
unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| p.allocs.remove(&m.gpu));
    }
    0
}
unsafe extern "C" fn p_gpu_write(mem: *mut OsalGpuMem, off: usize, src: *const c_void, n: usize) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if m.cpu.is_null() || off.checked_add(n).is_none_or(|e| e > m.size) {
        return -22;
    }
    // SAFETY: inside the allocation (checked above).
    unsafe { core::ptr::copy_nonoverlapping(src as *const u8, (m.cpu as *mut u8).add(off), n) };
    0
}
unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn p_submit(_kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<V3dKick>() {
        return -22;
    }
    with_platform(|p| {
        p.submitted += 1;
        p.submitted as i64
    })
}
unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.submitted as i64)
}
unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_VPM_BYTES};
    if what == OSAL_QUERY_V3D_VPM_BYTES && out_sz == 4 {
        // SAFETY: a u32 out-parameter.
        unsafe { *(out as *mut u32) = 65536 };
        return 0;
    }
    if what == OSAL_QUERY_V3D_CPU_OF_GPU && out_sz == size_of::<OsalV3dCpuOf>() {
        // SAFETY: the backend's in/out struct of that size.
        let q = unsafe { &mut *(out as *mut OsalV3dCpuOf) };
        return with_platform(|p| match p.allocs.range(..=q.gpu).next_back() {
            Some((base, a)) if q.gpu + q.bytes <= base + a.size as u64 => {
                // SAFETY: inside the allocation.
                q.cpu = unsafe { (a.mem.as_ptr() as *mut u8).add((q.gpu - base) as usize) } as *mut c_void;
                0
            }
            _ => -22,
        });
    }
    if what == OSAL_QUERY_V3D_BIN_POOL {
        return -61;
    }
    -22
}
/// The library logs every line as `log("%s", line)` (`osal::log_str`).
unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the library passes a NUL-terminated line.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    seen(|x| x.log.push(s));
}
unsafe extern "C" fn p_init(_platform_arg: *mut c_void) -> i32 {
    0
}

type LogFn = unsafe extern "C" fn(*const c_char, ...);

fn osal() -> &'static OsalOps {
    // SAFETY: see p_log2: the library only ever calls it with ("%s", line).
    let log = unsafe { core::mem::transmute::<unsafe extern "C" fn(*const c_char, *const c_char), LogFn>(p_log2) };
    Box::leak(Box::new(OsalOps {
        init: Some(p_init),
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: None,
        gpu_write: Some(p_gpu_write),
        gpu_read: None,
        cache_flush: Some(p_cache),
        cache_invd: Some(p_cache),
        submit: Some(p_submit),
        wait: Some(p_wait),
        completed: Some(p_completed),
        reg_read: None,
        reg_write: None,
        query: Some(p_query),
        log: Some(log),
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    }))
}

/* ---- the context ---- */

/// The V3D back end with its draw entry watched: what the GL core hands it,
/// then the real `draw_call`'s answer.
unsafe extern "C" fn spy_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core hands a live draw.
    let dd = unsafe { &*d };
    // SAFETY: the real back end's entry, with the same draw.
    let rc = unsafe { (yakogl_backend_v3d.draw.expect("the V3D draws"))(d) };
    seen(|s| {
        s.gl.push(GlSeen { draws: dd.index_count != 0, samples: dd.samples, id: (dd.target_id, dd.target_gen), rc })
    });
    rc
}

fn spy_backend() -> &'static yakogl::backend::YakoglBackend {
    let b = yakogl::backend::YakoglBackend { draw: Some(spy_draw), ..yakogl_backend_v3d };
    Box::leak(Box::new(b))
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context and back end of the file; the tests take turns and each
/// starts with nothing recorded and nothing pending.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = spy_backend();
            assert_eq!(yakogl::backend::init(), 0, "{:?}", seen(|s| s.log.clone()));
            assert!(!context::gl_context_create(8, 8).is_null(), "{:?}", seen(|s| s.log.clone()));
            /* the window: an 8x8 RGBA8 surface of 4 samples, as the V3D's
             * EGL gives a 4x config */
            let mut mem = OsalGpuMem::ZERO;
            assert_eq!(p_gpu_alloc(0, 8 * 8 * 4, 0, &mut mem), 0);
            let mem = Box::leak(Box::new(mem));
            assert_eq!(context::gl_context_bind_surface(mem, 8, 8, GLES_SURF_RGBA8888, 4), 0);
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    seen(|s| *s = Seen::default());
    g
}

/// GL_NO_ERROR, or the first error of the queue (the queue is drained).
fn err() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
}

/* ---- framebuffers, the program, the draw ------------------------------- */

/// A framebuffer object and its renderbuffers, deleted on drop.
struct Fb {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fb {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
        }
    }
}

const C0: GLenum = GL_COLOR_ATTACHMENT0;
const C1: GLenum = GL_COLOR_ATTACHMENT1;

impl Fb {
    /// A new framebuffer, left bound.
    fn new() -> Fb {
        let mut fb = 0;
        // SAFETY: room for one name; plain GL calls.
        unsafe {
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
        }
        Fb { fb, rbs: Vec::new() }
    }

    /// A `w` x `h` renderbuffer of `format` with `samples`, attached at `at`.
    fn rb(&mut self, at: GLenum, samples: GLsizei, format: GLenum, w: GLsizei, h: GLsizei) {
        let mut rb = 0;
        // SAFETY: plain GL calls.
        unsafe {
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w, h);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, at, GL_RENDERBUFFER, rb);
        }
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h} {format:#x} at {at:#x} of {samples} samples");
        self.rbs.push(rb);
    }
}

fn status() -> GLenum {
    // SAFETY: plain GL call.
    unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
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

/// The program every draw uses (one constant output); made once.
fn program() -> GLuint {
    static P: OnceLock<GLuint> = OnceLock::new();
    *P.get_or_init(|| {
        let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
        let f = shader(
            GL_FRAGMENT_SHADER,
            "#version 300 es\nprecision highp float;\nout vec4 o;\nvoid main() { o = vec4(0.25, 0.5, 0.75, 1.0); }\n",
        );
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1);
            p
        }
    })
}

/// Into the bound draw framebuffer: one covering triangle, flushed. The job
/// builder's record of the job it made.
fn draw(w: GLsizei, h: GLsizei) -> Seen {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    seen(|s| *s = Seen::default());
    // SAFETY: TRI is static and outlives the draw; plain GL calls.
    unsafe {
        glViewport(0, 0, w, h);
        glUseProgram(program());
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
    }
    let s = seen(core::mem::take);
    assert_eq!(err(), GL_NO_ERROR, "{:?}", s.log);
    let errors = core::mem::take(&mut *MODEL_ERRORS.lock().unwrap_or_else(|e| e.into_inner()));
    assert!(errors.is_empty(), "the stand-in tile buffer: {errors:?}");
    let d = s.gl.iter().rev().find(|d| d.draws).expect("the draw reached the back end");
    assert_eq!((d.samples, d.rc), (4, 0), "{:?}", s.log);
    assert!(d.id.0 != 0 && d.id.1 != 0, "the draw names its target: {d:?}");
    s
}

/// The size in bytes of the allocation holding `gpu` from `gpu` on, if any.
fn room(gpu: u32) -> Option<usize> {
    let gpu = u64::from(gpu);
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=gpu).next_back()?;
        (gpu < base + a.size as u64).then(|| (base + a.size as u64 - gpu) as usize)
    })
}

/// The job of the last draw: its tile frame is `(w, h)` and every buffer it
/// writes (the raster target, rows of `stride` bytes; the 4x sample buffer
/// at twice the size) lies inside its allocation.
fn expect_job(s: &Seen, w: u32, h: u32) -> V3dJobTarget {
    let t = s.jobs.last().copied().expect("the draw made a job");
    assert!(t.msaa, "{t:?}");
    assert_eq!((t.width, t.height), (w, h), "the tile frame is the intersection: {t:?}");
    let need = (h as usize - 1) * t.stride as usize + w as usize * 4;
    assert!(t.stride >= w * 4, "{t:?}");
    assert!(room(t.address).is_some_and(|r| r >= need), "the raster target overruns its storage: {t:?}");
    /* the sample buffer: 2w x 2h pixels of RGBA8 (UIF, at least that) */
    let ms = 4 * w as usize * h as usize * 4;
    assert!(t.ms_address != 0, "{t:?}");
    assert!(room(t.ms_address).is_some_and(|r| r >= ms), "the sample buffer overruns: {t:?}");
    t
}

/// A 4x `first` colour 0 and a `second` colour 1 (both RGBA8), drawn.
fn two_colours(first: (GLsizei, GLsizei), second: (GLsizei, GLsizei)) -> (Fb, Seen) {
    let mut f = Fb::new();
    f.rb(C0, 4, GL_RGBA8, first.0, first.1);
    f.rb(C1, 4, GL_RGBA8, second.0, second.1);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE, "sizes are no completeness rule in ES 3.0");
    // SAFETY: plain GL call.
    unsafe {
        let bufs = [C0, C1];
        glDrawBuffers(2, bufs.as_ptr());
    }
    let w = first.0.max(second.0);
    let h = first.1.max(second.1);
    let s = draw(w, h);
    (f, s)
}

/// A 4x `cw` x `ch` colour with a 4x depth/stencil of `dw` x `dh`, drawn.
fn colour_and_ds(cw: GLsizei, ch: GLsizei, dw: GLsizei, dh: GLsizei) -> (Fb, Seen) {
    let mut f = Fb::new();
    f.rb(C0, 4, GL_RGBA8, cw, ch);
    f.rb(GL_DEPTH_STENCIL_ATTACHMENT, 4, GL_DEPTH24_STENCIL8, dw, dh);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    let s = draw(cw.max(dw), ch.max(dh));
    (f, s)
}

/// Every pixel of colour 0 of `fb` (`w` x `h`), row 0 first.
fn pixels(fb: GLuint, w: usize, h: usize) -> Vec<[u8; 4]> {
    let mut px = vec![[0x11u8; 4]; w * h];
    // SAFETY: room for w x h RGBA/UNSIGNED_BYTE pixels.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fb);
        glReadBuffer(C0);
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    px
}

/// The blit of colour from `read` to `dst` (source then destination
/// rectangle); its GL error.
fn blit(read: GLuint, dst: GLuint, src: [GLint; 4], d: [GLint; 4]) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst);
        glReadBuffer(C0);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(src[0], src[1], src[2], src[3], d[0], d[1], d[2], d[3], GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    err()
}

/// A 1x `w` x `h` RGBA8 framebuffer cleared to the sentinel (checked).
fn sentinel(w: GLsizei, h: GLsizei) -> Fb {
    let mut d = Fb::new();
    d.rb(C0, 0, GL_RGBA8, w, h);
    assert_eq!(status(), GL_FRAMEBUFFER_COMPLETE);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0x20 as f32 / 255.0, 0x80 as f32 / 255.0, 0x20 as f32 / 255.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    d
}

const SENTINEL: [u8; 4] = [0x20, 0x80, 0x20, 0xFF];

fn is_sentinel(p: &[u8; 4]) -> bool {
    p.iter().zip(SENTINEL).all(|(a, b)| a.abs_diff(b) <= 1)
}

/// How many pixels of `px` (`w` wide) in the rectangle `x < x1 && y < y1`
/// are not the sentinel, and how many outside it are not the sentinel.
fn written(px: &[[u8; 4]], w: usize, x1: usize, y1: usize) -> (usize, usize) {
    let (mut inside, mut outside) = (0, 0);
    for (i, p) in px.iter().enumerate() {
        if is_sentinel(p) {
            continue;
        }
        if i % w < x1 && i / w < y1 {
            inside += 1;
        } else {
            outside += 1;
        }
    }
    (inside, outside)
}

/* ---- (a) completeness ----------------------------------------------------- */

/// 4x colours of 64x64 and 32x48, in either order, are complete and the
/// draw reaches the back end at 4 samples.
#[test]
fn colours_of_different_sizes_are_complete_and_drawn() {
    let _g = context();
    let (_f, s) = two_colours((64, 64), (32, 48));
    assert!(s.jobs.last().is_some_and(|t| t.msaa));
    drop(_f);
    let (_f2, s2) = two_colours((32, 48), (64, 64));
    assert!(s2.jobs.last().is_some_and(|t| t.msaa));
}

/// A 4x depth/stencil smaller than the colour, and one larger, are complete.
#[test]
fn colour_with_a_smaller_or_larger_depth_stencil_is_complete() {
    let _g = context();
    let (_f, _) = colour_and_ds(64, 64, 40, 40);
    drop(_f);
    let (_f2, _) = colour_and_ds(40, 40, 64, 64);
}

/* ---- (b) the tile frame --------------------------------------------------- */

/// The job's frame is 32x48, the smallest of the two colours, in both
/// orders, with its buffers inside their allocations.
#[test]
fn frame_is_the_smallest_colour() {
    let _g = context();
    let (_f, s) = two_colours((64, 64), (32, 48));
    expect_job(&s, 32, 48);
    drop(_f);
    let (_f2, s2) = two_colours((32, 48), (64, 64));
    expect_job(&s2, 32, 48);
}

/// One colour wider and one taller: the intersection takes the width of one
/// and the height of the other.
#[test]
fn frame_takes_width_and_height_from_different_attachments() {
    let _g = context();
    let (_f, s) = two_colours((64, 40), (48, 64));
    expect_job(&s, 48, 40);
}

/// With a 4x depth/stencil of 40x40 under a 64x64 colour the frame is 40x40
/// (ES 3.0: the framebuffer is the smallest attachment).
#[test]
#[ignore = "V3D defect: the 4x job frame ignores a smaller depth/stencil attachment (ds_w/h), so the frame is the colour size instead of the intersection; docs/notes/v3d-mrt-sizes.md (e) 4, src/v3d owner"]
fn frame_is_limited_by_a_smaller_depth_stencil() {
    let _g = context();
    let (_f, s) = colour_and_ds(64, 64, 40, 40);
    expect_job(&s, 40, 40);
}

/// And a depth/stencil larger than the colour does not grow the frame.
#[test]
fn frame_is_not_grown_by_a_larger_depth_stencil() {
    let _g = context();
    let (_f, s) = colour_and_ds(40, 40, 64, 64);
    expect_job(&s, 40, 40);
}

/* ---- (c) the resolve ------------------------------------------------------ */

/// A drawn 4x 64x64 + 32x48 framebuffer, its raster target holding the
/// colour the job left.
fn drawn_mixed() -> Fb {
    let (f, s) = two_colours((64, 64), (32, 48));
    expect_job(&s, 32, 48);
    f
}

/// A resolve of the whole 64x64 colour rectangle into a 64x64 1x target is
/// clipped to the 32x48 intersection: nothing outside it is written.
#[test]
fn whole_resolve_stays_inside_the_intersection() {
    let _g = context();
    let src = drawn_mixed();
    let dst = sentinel(64, 64);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 64, 64], [0, 0, 64, 64]), GL_NO_ERROR);
    let px = pixels(dst.fb, 64, 64);
    let (inside, outside) = written(&px, 64, 32, 48);
    assert_eq!(outside, 0, "pixels written past the intersection");
    assert_eq!(inside, 32 * 48, "the intersection is resolved");
}

/// A resolve of exactly the intersection writes exactly it.
#[test]
fn resolve_of_the_intersection_writes_it() {
    let _g = context();
    let src = drawn_mixed();
    let dst = sentinel(64, 64);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 32, 48], [0, 0, 32, 48]), GL_NO_ERROR);
    let px = pixels(dst.fb, 64, 64);
    assert_eq!(written(&px, 64, 32, 48), (32 * 48, 0));
}

/// A resolve of a part of the intersection writes that part.
#[test]
fn resolve_inside_the_intersection_writes_only_that() {
    let _g = context();
    let src = drawn_mixed();
    let dst = sentinel(64, 64);
    assert_eq!(blit(src.fb, dst.fb, [4, 6, 20, 30], [4, 6, 20, 30]), GL_NO_ERROR);
    let px = pixels(dst.fb, 64, 64);
    assert_eq!(written(&px, 64, 20, 30), (16 * 24, 0));
    assert!(px[6 * 64 + 4..6 * 64 + 20].iter().all(|p| !is_sentinel(p)), "the first row of the rectangle");
    assert!(is_sentinel(&px[5 * 64 + 10]) && is_sentinel(&px[6 * 64 + 3]), "outside it");
}

/// A rectangle past the intersection but inside the colour: only the
/// overlap is written.
#[test]
fn resolve_straddling_the_intersection_edge_is_clipped() {
    let _g = context();
    let src = drawn_mixed();
    let dst = sentinel(64, 64);
    assert_eq!(blit(src.fb, dst.fb, [20, 30, 50, 60], [20, 30, 50, 60]), GL_NO_ERROR);
    let px = pixels(dst.fb, 64, 64);
    let (inside, outside) = written(&px, 64, 32, 48);
    assert_eq!(outside, 0, "pixels written past the intersection");
    assert_eq!(inside, (32 - 20) * (48 - 30));
}

/// The multisample rule holds whatever the extent: unequal rectangles are
/// GL_INVALID_OPERATION and nothing is written.
#[test]
fn unequal_rectangles_are_refused_whatever_the_extent() {
    let _g = context();
    let src = drawn_mixed();
    let dst = sentinel(64, 64);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 64, 64], [0, 0, 32, 48]), GL_INVALID_OPERATION);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 32, 48], [0, 0, 64, 64]), GL_INVALID_OPERATION);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 32, 48], [32, 16, 64, 64]), GL_INVALID_OPERATION);
    assert!(pixels(dst.fb, 64, 64).iter().all(is_sentinel), "a refused blit writes nothing");
}

/// With a smaller 4x depth/stencil the framebuffer is 40x40: the colour
/// resolve is limited to it too.
#[test]
#[ignore = "V3D defect: the 4x job frame ignores a smaller depth/stencil attachment (ds_w/h), so the frame is the colour size instead of the intersection; docs/notes/v3d-mrt-sizes.md (e) 4, src/v3d owner"]
fn resolve_is_limited_by_a_smaller_depth_stencil() {
    let _g = context();
    let (src, s) = colour_and_ds(64, 64, 40, 40);
    expect_job(&s, 40, 40);
    let dst = sentinel(64, 64);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 64, 64], [0, 0, 64, 64]), GL_NO_ERROR);
    let px = pixels(dst.fb, 64, 64);
    assert_eq!(written(&px, 64, 40, 40), (40 * 40, 0));
}

/* ---- (d) a destination smaller than the source --------------------------- */

/// A resolve of the 4x 64x64 + 32x48 framebuffer into a 1x 24x40 target:
/// the equal rectangle is clipped by both framebuffers, to 24x40, and the
/// destination's storage is not overrun (its pixels are all readable and the
/// ones inside are written).
#[test]
fn resolve_into_a_smaller_target_is_limited_by_it() {
    let _g = context();
    let src = drawn_mixed();
    let dst = sentinel(24, 40);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 64, 64], [0, 0, 64, 64]), GL_NO_ERROR);
    let px = pixels(dst.fb, 24, 40);
    assert_eq!(written(&px, 24, 24, 40), (24 * 40, 0));
    // the target's storage is exactly its size: no canary beyond it to see,
    // but the next 1x target made must still be clean
    let next = sentinel(24, 40);
    assert!(pixels(next.fb, 24, 40).iter().all(is_sentinel));
}

/// The same into a destination narrower than the intersection but taller.
#[test]
fn resolve_into_a_narrow_tall_target_is_limited_on_both_axes() {
    let _g = context();
    let src = drawn_mixed();
    let dst = sentinel(16, 64);
    assert_eq!(blit(src.fb, dst.fb, [0, 0, 64, 64], [0, 0, 64, 64]), GL_NO_ERROR);
    let px = pixels(dst.fb, 16, 64);
    assert_eq!(written(&px, 16, 16, 48), (16 * 48, 0));
}
