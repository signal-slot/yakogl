// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glInvalidateFramebuffer and glInvalidateSubFramebuffer on a 4x V3D
//! framebuffer object, each followed by another draw and a glBlitFramebuffer
//! resolve into a 1x target read back, through the GL API, the real GL core
//! and the real V3D back end (`draw_call`, `attachment_gone`) on the host.
//! docs/notes/es3-msaa-renderbuffers.md (item v3d-msaa-invalidate-tests).
//!
//! What the GL core does (src/gl/framebuffer.rs `multisample_contents_gone`):
//! a whole-attachment glInvalidateFramebuffer tells the back end that each
//! named 4x renderbuffer's contents are gone (`attachment_gone`); the V3D
//! back end drops the colour renderbuffer's samples and the depth/stencil
//! buffer's history (src/v3d/backend.rs `v3d_attachment_gone`), so the next
//! job starts RT 0 from the clear colour (`V3dJobClear::load_rt0` false) and
//! loads no depth/stencil. glInvalidateSubFramebuffer keeps everything (ES
//! 3.0 4.5.1 allows it): the next job loads the samples.
//!
//! The job builder is stood in for as in tests/es3_msaa_v3d_clear.rs (see
//! its header), with one addition: an application draw of the full-screen
//! quad paints the colour its fragment shader writes (`DRAW`) over the
//! draw's scissor box, the whole target without one. The depth test is not
//! modelled: what the host sees of it is the draw's state and the job's
//! depth/stencil load, store and clear value (BOARD-UNVERIFIED, no Pi 4 run).
//! So "the resolve shows the new draw" is checked as pixels: inside what the
//! new draw painted, its colour; where it did not reach, the earlier draw's.
//!
//! ES 3.0 4.5.1 leaves invalidated contents undefined, so nothing here
//! asserts a pixel that only the invalidated contents could give; every case
//! matches the specification today (the one draw whose depth outcome is
//! undefined is named `_today`), so no test is `#[ignore]`d.
//!
//! Every test needs `msaa-fbo`; without it the file has no tests.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_v3d_invalidate
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo

#![cfg(feature = "msaa-fbo")]
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]
#![allow(dead_code)]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::backend::{GlesDraw, GLES_MAX_TARGETS};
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
    /// `targets[..num_targets]`: (gpu, format).
    targets: Vec<(u64, u8)>,
    samples: u8,
    /// `target_id`, `target_gen` and the per-target arrays.
    id: (u32, u32),
    ids: [u32; GLES_MAX_TARGETS],
    gens: [u32; GLES_MAX_TARGETS],
    do_clear: bool,
    depth_test: bool,
    scissor: bool,
    scissor_rect: [i32; 4],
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
    tiles: (u32, u32),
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
    /* A clear quad, or an application draw of the full-screen quad while
     * `DRAW` names its colour (the GL draw `spy_draw` is passing on), writes
     * its colour to every pixel of the draw's scissor box, the whole target
     * without one; any other draw is not rasterised. */
    // SAFETY: the draw's state lives for the call.
    let st = unsafe { *d.st };
    let quad = QUAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    let mut paint = PAINT.lock().unwrap_or_else(|e| e.into_inner());
    match quad {
        Some(rgba8) => {
            let rect = if st.scissor {
                [st.scissor_minx, st.scissor_miny, st.scissor_maxx, st.scissor_maxy]
            } else {
                [0, 0, j.t.width, j.t.height]
            };
            paint.push(Paint::Quad(rect, rgba8));
        }
        None => paint.push(Paint::Other),
    }
    V3D_JOB_OK
}

/// What a draw of the current job wrote, as far as the stand-in models it.
#[derive(Clone, Copy, Debug)]
enum Paint {
    /// A clear quad, or the full-screen application quad: its box (min x, min
    /// y, max x, max y; max exclusive) and its colour, RGBA8 with R in the low
    /// byte.
    Quad([u32; 4], u32),
    /// A draw that is not modelled as a quad: its pixels are not modelled.
    Other,
}

/// The colour of the full-screen quad the application draws next (RGBA8, R
/// in the low byte; the fragment shader's constant), `None`: not modelled.
static DRAW: Mutex<Option<u32>> = Mutex::new(None);

/// The clear quad colour of the GL draw `spy_draw` hands the back end
/// (RGBA8, R in the low byte), taken by the job builder's next draw.
static QUAD: Mutex<Option<u32>> = Mutex::new(None);
/// The draws of the job being built, in order.
static PAINT: Mutex<Vec<Paint>> = Mutex::new(Vec::new());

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
    /* The tile store of a job that draws nothing and loads nothing: every
     * sample is the clear colour, so the resolved raster store of RT 0 is
     * that colour at every pixel (v3d_job.h `msaa`). A job with draws is not
     * modelled (the stand-in rasterises nothing) and leaves memory alone. */
    let paint = core::mem::take(&mut *PAINT.lock().unwrap_or_else(|e| e.into_inner()));
    if t.msaa && t.address != 0 && !t.typed {
        if !c.load_rt0 {
            store_clear(t.address, t.stride, [0, 0, t.width, t.height], c.rgba8);
        }
        for p in paint {
            if let Paint::Quad(rect, rgba8) = p {
                store_clear(t.address, t.stride, rect, rgba8);
            }
        }
    }
    true
}

/// Fill the box `[minx, miny, maxx, maxy)` of an RGBA8 raster at GPU
/// address `gpu` (row pitch `stride`, row 0 the tile list's row 0) with
/// `rgba8` (R in the low byte), in the platform's host memory.
fn store_clear(gpu: u32, stride: u32, [minx, miny, maxx, maxy]: [u32; 4], rgba8: u32) {
    if minx >= maxx || miny >= maxy {
        return;
    }
    let gpu = u64::from(gpu);
    let end = u64::from(stride) * u64::from(maxy - 1) + u64::from(maxx) * 4;
    with_platform(|p| {
        let Some((&base, a)) = p.allocs.range_mut(..=gpu).next_back() else { return };
        assert!(gpu + end <= base + a.size as u64, "the box lies inside the raster's allocation");
        // SAFETY: inside the allocation (asserted above).
        let raster = unsafe { (a.mem.as_mut_ptr() as *mut u8).add((gpu - base) as usize) };
        for y in miny as usize..maxy as usize {
            for x in minx as usize..maxx as usize {
                // SAFETY: as above: row y, pixel x of the box.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        rgba8.to_le_bytes().as_ptr(),
                        raster.add(y * stride as usize + x * 4),
                        4,
                    )
                };
            }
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
    seen(|s| s.tilings.push(Tiling { rts, msaa, max_bpp, tile: (t.tile_w, t.tile_h), tiles: (t.tiles_x, t.tiles_y) }));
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
    /* a clear quad's colour, or the full-screen draw's (`DRAW`), for the
     * job builder's next draw (`Paint`) */
    *QUAD.lock().unwrap_or_else(|e| e.into_inner()) = if dd.clear_quad {
        Some(u32::from_le_bytes(dd.clear_rgba.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)))
    } else if dd.index_count != 0 {
        *DRAW.lock().unwrap_or_else(|e| e.into_inner())
    } else {
        None
    };
    // SAFETY: the real back end's entry, with the same draw.
    let rc = unsafe { (yakogl_backend_v3d.draw.expect("the V3D draws"))(d) };
    QUAD.lock().unwrap_or_else(|e| e.into_inner()).take();
    let n = (dd.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    seen(|s| {
        s.gl.push(GlSeen {
            draws: dd.index_count != 0,
            targets: dd.targets[..n].iter().map(|t| (t.gpu, t.format)).collect(),
            samples: dd.samples,
            do_clear: dd.do_clear,
            depth_test: dd.depth_test,
            scissor: dd.scissor,
            scissor_rect: dd.scissor_rect,
            id: (dd.target_id, dd.target_gen),
            ids: dd.target_ids,
            gens: dd.target_gens,
            rc,
        })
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
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_SCISSOR_TEST);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    seen(|s| *s = Seen::default());
    PAINT.lock().unwrap_or_else(|e| e.into_inner()).clear();
    *DRAW.lock().unwrap_or_else(|e| e.into_inner()) = None;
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

struct Fbo {
    fb: GLuint,
    rbs: Vec<GLuint>,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            glUseProgram(0);
        }
    }
}

/// A bound `w`x`h` framebuffer with one RGBA8 renderbuffer of `samples`
/// (0: plain storage); storage and completeness are asserted.
fn framebuffer(samples: GLsizei, w: GLsizei, h: GLsizei) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w, h);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        glViewport(0, 0, w, h);
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples} samples");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{w}x{h}");
    }
    Fbo { fb, rbs: vec![rb] }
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

/// Use a program whose fragment shader writes the constant `rgba`, and let
/// the stand-in paint the full-screen quad in that colour.
fn program(rgba: [u8; 4]) {
    let v = shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        &format!(
            "#version 300 es\nprecision highp float;\nlayout(location = 0) out vec4 o;\nvoid main() {{ o = vec4({:.1}, {:.1}, {:.1}, {:.1}); }}\n",
            f32::from(rgba[0]) / 255.0,
            f32::from(rgba[1]) / 255.0,
            f32::from(rgba[2]) / 255.0,
            f32::from(rgba[3]) / 255.0,
        ),
    );
    *DRAW.lock().unwrap_or_else(|e| e.into_inner()) = Some(u32::from_le_bytes(rgba));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);
    }
}

/// Resolve blit of `read` into a fresh 1x framebuffer of the same size, then
/// the pixel at each (x, y) of `probes` read back from it; the blit's error
/// and the bytes.
fn resolve_and_read(read: &Fbo, w: GLint, h: GLint, probes: &[(GLint, GLint)]) -> (GLenum, Vec<[u8; 4]>) {
    let dst = framebuffer(0, w, h);
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, w, h, 0, 0, w, h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    let e = err();
    let mut px = Vec::new();
    // SAFETY: four bytes per read, inside the framebuffer.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
        for &(x, y) in probes {
            let mut p = [0xAAu8; 4];
            glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void);
            assert_eq!(err(), GL_NO_ERROR, "glReadPixels at ({x}, {y}) of {w}x{h}");
            px.push(p);
        }
    }
    drop(dst);
    (e, px)
}

/// A 4x depth/stencil renderbuffer of `w`x`h`, attached to the bound
/// framebuffer; completeness is asserted.
fn attach_ds(fbo: &mut Fbo, w: GLsizei, h: GLsizei) {
    let mut rb = 0;
    // SAFETY: plain GL calls; one name.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_DEPTH24_STENCIL8, w, h);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb);
        assert_eq!(err(), GL_NO_ERROR);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    }
    fbo.rbs.push(rb);
}

const RED: [u8; 4] = [255, 0, 0, 255];
const GREEN: [u8; 4] = [0, 255, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const W: GLint = 16;
const H: GLint = 16;
/// The frame's corners and centre.
const ALL: [(GLint, GLint); 5] = [(0, 0), (W - 1, 0), (0, H - 1), (W - 1, H - 1), (W / 2, H / 2)];

/// Run `f` (GL calls on the bound 4x framebuffer), flush, and take what the
/// back end was handed and the job builder recorded; no GL error.
fn run(f: impl FnOnce()) -> Seen {
    seen(|s| *s = Seen::default());
    f();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let s = seen(core::mem::take);
    assert_eq!(err(), GL_NO_ERROR, "{:?}", s.log);
    s
}

/// `glInvalidateFramebuffer` of the bound framebuffer, and its error.
fn invalidate(atts: &[GLenum]) -> GLenum {
    // SAFETY: plain GL call; the list is as long as it says.
    unsafe { glInvalidateFramebuffer(GL_FRAMEBUFFER, atts.len() as GLsizei, atts.as_ptr()) };
    err()
}

/// `glInvalidateSubFramebuffer` of the bound framebuffer, and its error.
fn invalidate_sub(atts: &[GLenum], r: [GLint; 4]) -> GLenum {
    // SAFETY: as above.
    unsafe { glInvalidateSubFramebuffer(GL_FRAMEBUFFER, atts.len() as GLsizei, atts.as_ptr(), r[0], r[1], r[2], r[3]) };
    err()
}

/// Draw the full-screen quad (z = 0) in `rgba` with the current state.
fn draw_quad(rgba: [u8; 4]) {
    static QUAD_XY: [f32; 24] = [
        -1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, //
        -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0,
    ];
    program(rgba);
    // SAFETY: plain GL calls; the vertices are a static.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD_XY.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }
}

/// The application draws of `s`: each reached the back end at 4 samples and
/// was accepted; the last one.
fn last_draw(s: &Seen) -> GlSeen {
    let draws: Vec<_> = s.gl.iter().filter(|d| d.draws).collect();
    assert!(!draws.is_empty(), "the draw reached the back end: {:?}", s.log);
    for d in &draws {
        assert!(d.samples == 4 && d.rc == 0 && d.targets.len() == 1, "{d:?}");
        assert!(d.id.0 != 0 && d.id == (d.ids[0], d.gens[0]), "{d:?}");
    }
    (*draws.last().unwrap()).clone()
}

/// The one 4x job of `s` and how it ended.
fn one_job(s: &Seen) -> V3dJobClear {
    assert_eq!(s.jobs.len(), 1, "one job: {:?}", s.log);
    assert!(s.jobs[0].msaa && s.jobs[0].ms_address != 0, "{:?}", s.jobs[0]);
    *s.clears.last().expect("the job ended")
}

/// The resolve into a 1x framebuffer and a readback of `probes`: no error,
/// and every probe reads `want`.
fn assert_resolves(fbo: &Fbo, probes: &[(GLint, GLint)], want: [u8; 4]) {
    let (e, px) = resolve_and_read(fbo, W, H, probes);
    assert_eq!(e, GL_NO_ERROR, "the resolve blit");
    assert_eq!(px.len(), probes.len());
    for (p, at) in px.iter().zip(probes) {
        assert_eq!(*p, want, "the resolved pixel at {at:?}: {px:?}");
    }
}

/// A 4x colour framebuffer cleared to blue and drawn red, flushed and
/// resolved: red everywhere. Bound on return.
fn drawn_red() -> Fbo {
    let fbo = framebuffer(4, W, H);
    let s = run(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.0, 0.0, 1.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
        }
        draw_quad(RED);
    });
    last_draw(&s);
    assert!(!one_job(&s).load_rt0, "new storage loads nothing");
    assert_resolves(&fbo, &ALL, RED);
    // SAFETY: plain GL call on a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    fbo
}

/// Control: without an invalidate the second draw continues the frame, so its
/// job loads the samples the first one left (what the whole-invalidate cases
/// are measured against), and the resolve shows the new draw everywhere.
#[test]
fn control_draw_draw_resolve() {
    let _g = context();
    let fbo = drawn_red();
    let s = run(|| draw_quad(GREEN));
    last_draw(&s);
    assert!(one_job(&s).load_rt0, "the second job reloads the first one's samples: {:?}", s.clears);
    assert_resolves(&fbo, &ALL, GREEN);
}

/// A whole glInvalidateFramebuffer of GL_COLOR_ATTACHMENT0, then a draw
/// without a clear: the back end has dropped the samples, so the job starts
/// RT 0 from the clear colour and loads nothing; the same target identity
/// is drawn; the resolve shows the new draw.
#[test]
fn invalidate_color_whole_then_draw() {
    let _g = context();
    let fbo = drawn_red();
    let s = run(|| {
        assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR, "the invalidate");
        draw_quad(GREEN);
    });
    let d = last_draw(&s);
    assert!(!d.do_clear, "no clear was asked: {d:?}");
    assert!(!one_job(&s).load_rt0, "the invalidated samples are not loaded");
    assert_resolves(&fbo, &ALL, GREEN);
}

/// glInvalidateFramebuffer of GL_COLOR_ATTACHMENT0 through
/// GL_DRAW_FRAMEBUFFER, and through GL_READ_FRAMEBUFFER with the 4x
/// framebuffer bound for reading only: the same as GL_FRAMEBUFFER.
#[test]
fn invalidate_color_draw_and_read_targets() {
    let _g = context();
    let fbo = drawn_red();
    let s = run(|| {
        let a = [GL_COLOR_ATTACHMENT0];
        // SAFETY: one attachment enum.
        unsafe { glInvalidateFramebuffer(GL_DRAW_FRAMEBUFFER, 1, a.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR, "the invalidate");
        draw_quad(GREEN);
    });
    last_draw(&s);
    assert!(!one_job(&s).load_rt0, "GL_DRAW_FRAMEBUFFER: the samples went");
    assert_resolves(&fbo, &ALL, GREEN);

    /* the 4x framebuffer bound for reading only, the draw framebuffer 0 */
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo.fb);
        let a = [GL_COLOR_ATTACHMENT0];
        glInvalidateFramebuffer(GL_READ_FRAMEBUFFER, 1, a.as_ptr());
        assert_eq!(err(), GL_NO_ERROR, "the read invalidate");
        glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb);
    }
    let s = run(|| draw_quad(BLUE));
    last_draw(&s);
    assert!(!one_job(&s).load_rt0, "GL_READ_FRAMEBUFFER: the samples went");
    assert_resolves(&fbo, &ALL, BLUE);
}

/// The same invalidate with nothing drawn after it: the resolve alone is
/// accepted (the contents are undefined, not an error), and begins no job.
/// Its pixels are not asserted: after an invalidate any value is legal.
#[test]
fn invalidate_color_then_resolve_only() {
    let _g = context();
    let fbo = drawn_red();
    let s = run(|| {
        assert_eq!(invalidate(&[GL_COLOR_ATTACHMENT0]), GL_NO_ERROR, "the invalidate");
    });
    assert!(s.jobs.is_empty(), "the invalidate alone begins no job: {:?}", s.log);
    let (e, px) = resolve_and_read(&fbo, W, H, &ALL);
    assert_eq!(e, GL_NO_ERROR, "the resolve blit");
    assert_eq!(px.len(), ALL.len());
    assert!(px.iter().all(|p| *p == px[0]), "{px:?}");
}

/// glInvalidateSubFramebuffer of a box of GL_COLOR_ATTACHMENT0 (and of boxes
/// past the corner and wholly outside the frame, which ES 3.0 4.5.1 allows),
/// then a draw scissored to the box: the samples are kept (the job loads RT
/// 0), so the resolve shows the new draw inside the box and the earlier draw
/// outside it.
#[test]
fn invalidate_color_sub_then_draw() {
    let _g = context();
    let fbo = drawn_red();
    let s = run(|| {
        assert_eq!(invalidate_sub(&[GL_COLOR_ATTACHMENT0], [2, 8, 5, 6]), GL_NO_ERROR, "the sub invalidate");
        assert_eq!(invalidate_sub(&[GL_COLOR_ATTACHMENT0], [W - 2, H - 2, 100, 100]), GL_NO_ERROR, "past the corner");
        assert_eq!(invalidate_sub(&[GL_COLOR_ATTACHMENT0], [500, 500, 4, 4]), GL_NO_ERROR, "wholly outside");
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            glScissor(2, 8, 5, 6);
        }
        draw_quad(GREEN);
        // SAFETY: plain GL call.
        unsafe { glDisable(GL_SCISSOR_TEST) };
    });
    let d = last_draw(&s);
    assert!(d.scissor && d.scissor_rect == [2, 8, 5, 6], "{d:?}");
    assert!(one_job(&s).load_rt0, "a sub invalidate keeps the samples");
    /* inside the box x 2..=6, y 8..=13, and one pixel past each edge */
    assert_resolves(&fbo, &[(2, 8), (6, 8), (2, 13), (6, 13), (4, 10)], GREEN);
    assert_resolves(&fbo, &[(1, 10), (7, 10), (4, 7), (4, 14), (0, 0), (W - 1, H - 1)], RED);
}

/// glInvalidateSubFramebuffer of the whole frame, then a full-screen draw:
/// no error, the samples are kept, the resolve shows the new draw.
#[test]
fn invalidate_color_sub_whole_frame_then_draw() {
    let _g = context();
    let fbo = drawn_red();
    let s = run(|| {
        assert_eq!(invalidate_sub(&[GL_COLOR_ATTACHMENT0], [0, 0, W, H]), GL_NO_ERROR, "the sub invalidate");
        draw_quad(GREEN);
    });
    last_draw(&s);
    assert!(one_job(&s).load_rt0, "a sub invalidate keeps the samples");
    assert_resolves(&fbo, &ALL, GREEN);
}

/// Invalidating attachments the framebuffer does not have (depth, stencil,
/// depth-stencil, the colour points past 0 below GL_MAX_COLOR_ATTACHMENTS
/// of a colour-only 4x framebuffer), whole and sub: no error (ES 3.0 4.5.1
/// errs only on enums that name no attachment point, GL_INVALID_OPERATION
/// for the point at the maximum), and the colour samples are untouched: the
/// next job loads them and the resolve shows the new draw where it painted
/// and the earlier draw where it did not. An empty list changes nothing.
#[test]
fn invalidate_absent_attachments_no_error() {
    let _g = context();
    let fbo = drawn_red();
    let mut max: GLint = 0;
    // SAFETY: one integer.
    unsafe { glGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &mut max) };
    /* 3 on the V3D today, below ES 3.0's 4 (src/gl/context.rs
     * `max_draw_buffers`, not this file's subject): the points it names */
    assert!(max >= 1, "{max}");
    let mut a = vec![GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT, GL_DEPTH_STENCIL_ATTACHMENT];
    a.extend((1..max as GLenum).map(|m| GL_COLOR_ATTACHMENT0 + m));
    for (i, &e) in a.iter().enumerate() {
        assert_eq!(invalidate(&[e]), GL_NO_ERROR, "glInvalidateFramebuffer of absent attachment {i} (0x{e:x})");
        assert_eq!(
            invalidate_sub(&[e], [0, 0, W, H]),
            GL_NO_ERROR,
            "glInvalidateSubFramebuffer of absent attachment {i} (0x{e:x})"
        );
    }
    assert_eq!(invalidate(&a), GL_NO_ERROR, "all of them at once");
    assert_eq!(invalidate(&[]), GL_NO_ERROR, "no attachment at all");
    /* the first point past the maximum names no attachment point */
    let past = GL_COLOR_ATTACHMENT0 + max as GLenum;
    assert_eq!(invalidate(&[past]), GL_INVALID_OPERATION, "GL_COLOR_ATTACHMENT{max}");
    assert_eq!(invalidate_sub(&[past], [0, 0, W, H]), GL_INVALID_OPERATION, "GL_COLOR_ATTACHMENT{max}, sub");
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE);
    let s = run(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            glScissor(0, 0, 4, 4);
        }
        draw_quad(GREEN);
        // SAFETY: plain GL call.
        unsafe { glDisable(GL_SCISSOR_TEST) };
    });
    last_draw(&s);
    assert!(one_job(&s).load_rt0, "the colour samples were not invalidated");
    assert_resolves(&fbo, &[(0, 0), (3, 3)], GREEN);
    assert_resolves(&fbo, &[(4, 4), (W - 1, H - 1), (W / 2, H / 2)], RED);
}

/// A 4x colour + 4x depth/stencil framebuffer, cleared (depth 1) and drawn
/// red with the depth test (GL_LESS, the quad at depth 0) and flushed.
/// Bound on return.
fn drawn_red_ds() -> Fbo {
    let mut fbo = framebuffer(4, W, H);
    attach_ds(&mut fbo, W, H);
    let s = run(|| {
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.0, 0.0, 1.0, 1.0);
            glClearDepthf(1.0);
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
        }
        draw_quad(RED);
    });
    let d = last_draw(&s);
    assert!(d.depth_test, "{d:?}");
    let c = one_job(&s);
    assert!(!c.zs_load && c.z == 1.0, "cleared, not loaded: {c:?}");
    assert_resolves(&fbo, &ALL, RED);
    // SAFETY: plain GL call on a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    fbo
}

/// After the draws, the depth test off again (the context is shared).
fn depth_off() {
    // SAFETY: plain GL call.
    unsafe { glDisable(GL_DEPTH_TEST) };
}

/// glInvalidateFramebuffer of GL_DEPTH_STENCIL_ATTACHMENT, then a depth
/// clear and a draw with the depth test: no error, the job does not load the
/// invalidated depth/stencil, clears it to 1 and the draw passes; the colour
/// samples were not invalidated (the job loads RT 0) and the resolve shows
/// the new draw.
#[test]
fn invalidate_depth_stencil_then_clear_and_draw() {
    let _g = context();
    let fbo = drawn_red_ds();
    let s = run(|| {
        assert_eq!(invalidate(&[GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR, "the invalidate");
        // SAFETY: plain GL call.
        unsafe { glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT) };
        draw_quad(GREEN);
    });
    depth_off();
    let d = last_draw(&s);
    assert!(d.depth_test, "{d:?}");
    let c = one_job(&s);
    assert!(c.load_rt0, "the colour samples are kept: {c:?}");
    assert!(!c.zs_load && c.z == 1.0, "depth/stencil from the clear: {c:?}");
    assert_resolves(&fbo, &ALL, GREEN);
}

/// The same with GL_DEPTH_ATTACHMENT and GL_STENCIL_ATTACHMENT named apart,
/// and with GL_COLOR_ATTACHMENT0 as well: the colour starts from the clear
/// colour then, and the resolve still shows the new draw.
#[test]
fn invalidate_depth_and_stencil_apart_with_color() {
    let _g = context();
    let fbo = drawn_red_ds();
    let s = run(|| {
        assert_eq!(invalidate(&[GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT]), GL_NO_ERROR, "the invalidate");
        // SAFETY: plain GL call.
        unsafe { glClear(GL_DEPTH_BUFFER_BIT) };
        draw_quad(GREEN);
    });
    let d = last_draw(&s);
    assert!(d.depth_test, "{d:?}");
    let c = one_job(&s);
    assert!(c.load_rt0 && !c.zs_load && c.z == 1.0, "{c:?}");
    assert_resolves(&fbo, &ALL, GREEN);

    // SAFETY: plain GL call on a name this test made.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, fbo.fb) };
    let s = run(|| {
        assert_eq!(
            invalidate(&[GL_COLOR_ATTACHMENT0, GL_DEPTH_ATTACHMENT, GL_STENCIL_ATTACHMENT]),
            GL_NO_ERROR,
            "the invalidate"
        );
        // SAFETY: plain GL call.
        unsafe { glClear(GL_DEPTH_BUFFER_BIT) };
        draw_quad(BLUE);
    });
    depth_off();
    let d = last_draw(&s);
    assert!(d.depth_test, "{d:?}");
    let c = one_job(&s);
    assert!(!c.load_rt0 && !c.zs_load && c.z == 1.0, "{c:?}");
    assert_resolves(&fbo, &ALL, BLUE);
}

/// glInvalidateSubFramebuffer of depth/stencil, then a draw with the depth
/// test and no clear: the depth/stencil is kept, so the job loads it, and
/// the draw (depth 0 < 1) passes.
#[test]
fn invalidate_depth_stencil_sub_then_draw() {
    let _g = context();
    let fbo = drawn_red_ds();
    let s = run(|| {
        assert_eq!(invalidate_sub(&[GL_DEPTH_STENCIL_ATTACHMENT], [0, 0, W, H]), GL_NO_ERROR, "the sub invalidate");
        draw_quad(GREEN);
    });
    depth_off();
    let d = last_draw(&s);
    assert!(d.depth_test, "{d:?}");
    let c = one_job(&s);
    assert!(c.load_rt0 && c.zs_load, "colour and depth/stencil are loaded: {c:?}");
    assert_resolves(&fbo, &ALL, GREEN);
}

/// glInvalidateFramebuffer of depth/stencil, then a draw with the depth test
/// and no clear: ES 3.0 4.5.1 leaves the depth undefined, so whether the
/// draw passes is undefined; today the job loads no depth/stencil and starts
/// it from its clear value.
#[test]
fn invalidate_depth_stencil_then_draw_without_clear_today() {
    let _g = context();
    let fbo = drawn_red_ds();
    let s = run(|| {
        assert_eq!(invalidate(&[GL_DEPTH_STENCIL_ATTACHMENT]), GL_NO_ERROR, "the invalidate");
        draw_quad(GREEN);
    });
    depth_off();
    let d = last_draw(&s);
    assert!(d.depth_test, "{d:?}");
    let c = one_job(&s);
    assert!(c.load_rt0 && !c.zs_load, "{c:?}");
    assert_resolves(&fbo, &ALL, GREEN);
}
