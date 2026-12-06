// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Resolve blits of a part of a 4x framebuffer object on the V3D (plan item
//! v3d-msaa-region-tests), through the GL API, the real GL core and the real
//! V3D back end (`draw_call`), on the host. The source and destination
//! rectangles are equal (the only resolve ES 3.0 allows) but cover only part
//! of the surface.
//!
//! The harness is tests/es3_msaa_v3d_switch.rs's: the job builder is stood in
//! for and the tile rule is the real driver/src/v3d/v3d_frame.c; the stand-in
//! job end plays the tile buffer. A 4x job's TLB resolve writes the raster
//! target; the stand-in fills it with one colour, and the test then seeds the
//! raster target with a pattern whose pixel at (x, y) is unique, as the
//! resolve would have left an image of distinct pixels. The destination is a
//! 1x FBO cleared to a sentinel. A resolve of the whole surface into a second
//! 1x FBO is the reference (it also fixes the stored row order); a region
//! resolve must then equal the reference inside the rectangle and the
//! sentinel outside it.
//!
//! - (a) an inner rectangle;
//! - (b) a rectangle touching the right and top edges;
//! - (c) an odd-sized rectangle straddling the 32x32 tile boundaries of a
//!   100x70 surface;
//! - (d) two different regions resolved one after another into one
//!   destination: the union is resolved and the rest untouched;
//! - (e) the source is left as it was (a second whole resolve still gives the
//!   reference).
//!
//! What a host test cannot see: the shader's pixels and the 4x averaging.
//! BOARD-UNVERIFIED: no Pi 4 or reTerminal run.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_v3d_region
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo

//! What a host test cannot see: the shader's pixels, the control list, the 4x
//! averaging (the stand-in tile buffer holds one colour per target).
//! BOARD-UNVERIFIED: no Pi 4 or reTerminal run.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_v3d_switch
//! ```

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

struct Fbo {
    fb: GLuint,
    rb: GLuint,
    w: GLsizei,
    h: GLsizei,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(1, &self.rb);
        }
    }
}

/// A `w`x`h` RGBA8 framebuffer object of `samples` (0: plain storage), left
/// bound.
fn fbo(samples: GLsizei, w: GLsizei, h: GLsizei) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: room for one name each; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w, h);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples} samples");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{w}x{h} at {samples}");
    }
    Fbo { fb, rb, w, h }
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

/// The pattern's pixel at (x, y): unique per pixel up to 250 x 250.
fn pattern(x: usize, y: usize) -> [u8; 4] {
    [x as u8 + 1, y as u8 + 1, 0x55, 0xFF]
}

/// A drawn 4x `w`x`h` FBO whose raster target (what the job's TLB resolve
/// wrote) holds [`pattern`], row `y` at `address + y * stride`.
fn seeded_4x(w: GLsizei, h: GLsizei) -> Fbo {
    let f = fbo(4, w, h);
    let s = draw(w, h);
    let t = s.jobs.last().copied().expect("the draw made a job");
    assert!(t.msaa && t.address != 0 && t.stride >= w as u32 * 4, "{t:?}");
    with_platform(|p| {
        let (base, a) = p.allocs.range_mut(..=u64::from(t.address)).next_back().expect("the target's memory");
        let off = (u64::from(t.address) - base) as usize;
        assert!(off + (h as usize - 1) * t.stride as usize + w as usize * 4 <= a.size, "{t:?}");
        // SAFETY: the allocation's own words, viewed as bytes.
        let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
        for y in 0..h as usize {
            for x in 0..w as usize {
                let o = off + y * t.stride as usize + x * 4;
                bytes[o..o + 4].copy_from_slice(&pattern(x, y));
            }
        }
    });
    f
}

const SENTINEL: [u8; 4] = [0x20, 0x80, 0x20, 0xFF];

/// A fresh 1x FBO of `src`'s size cleared to [`SENTINEL`] (checked), left as
/// the draw framebuffer.
fn sentinel_dst(src: &Fbo) -> Fbo {
    let d = fbo(0, src.w, src.h);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0x20 as f32 / 255.0, 0x80 as f32 / 255.0, 0x20 as f32 / 255.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
    let px = read_all(&d);
    for (i, p) in px.iter().enumerate() {
        assert!(p.iter().zip(SENTINEL).all(|(a, b)| a.abs_diff(b) <= 1), "the clear: pixel {i} is {p:?}");
    }
    d
}

/// Every pixel of `f`, row 0 first, as glReadPixels gives them.
fn read_all(f: &Fbo) -> Vec<[u8; 4]> {
    let mut px = vec![[0u8; 4]; (f.w * f.h) as usize];
    // SAFETY: `px` holds w x h RGBA.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, f.fb);
        glReadPixels(0, 0, f.w, f.h, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR);
    px
}

/// The blit of the equal rectangle `r` (x0, y0, x1, y1) from `src` to `dst`;
/// its GL error.
fn resolve(src: &Fbo, dst: &Fbo, r: [GLint; 4]) -> GLenum {
    // SAFETY: plain GL calls on names this test made.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(r[0], r[1], r[2], r[3], r[0], r[1], r[2], r[3], GL_COLOR_BUFFER_BIT, GL_NEAREST);
    }
    err()
}

/// The image of a whole resolve of `src` into a fresh FBO: the reference.
fn reference(src: &Fbo) -> Vec<[u8; 4]> {
    let d = fbo(0, src.w, src.h);
    assert_eq!(resolve(src, &d, [0, 0, src.w, src.h]), GL_NO_ERROR, "the whole resolve");
    let px = read_all(&d);
    for y in 0..src.h as usize {
        for x in 0..src.w as usize {
            let p = px[y * src.w as usize + x];
            assert!(
                p == pattern(x, y) || p == pattern(x, src.h as usize - 1 - y),
                "the whole resolve at ({x}, {y}): {p:?}"
            );
        }
    }
    px
}

/// `got` equals `reference` inside the union of `rects` and [`SENTINEL`]
/// outside it; `what` names the case.
fn expect_regions(got: &[[u8; 4]], reference: &[[u8; 4]], w: usize, rects: &[[GLint; 4]], what: &str) {
    let inside = |x: usize, y: usize| {
        rects.iter().any(|r| (r[0] as usize..r[2] as usize).contains(&x) && (r[1] as usize..r[3] as usize).contains(&y))
    };
    let mut bad = Vec::new();
    for (i, p) in got.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let ok =
            if inside(x, y) { *p == reference[i] } else { p.iter().zip(SENTINEL).all(|(a, b)| a.abs_diff(b) <= 1) };
        if !ok {
            bad.push((x, y, *p));
        }
    }
    assert!(bad.is_empty(), "{what}: {} wrong pixels, the first {:?}", bad.len(), &bad[..bad.len().min(4)]);
}

/// One region resolve of a seeded `w`x`h` 4x FBO into a sentinel FBO.
fn one_region(w: GLsizei, h: GLsizei, r: [GLint; 4], what: &str) {
    let _g = context();
    let src = seeded_4x(w, h);
    let want = reference(&src);
    let dst = sentinel_dst(&src);
    assert_eq!(resolve(&src, &dst, r), GL_NO_ERROR, "{what}: the blit");
    expect_regions(&read_all(&dst), &want, w as usize, &[r], what);
}

/// (a) an inner rectangle of a 64x64 surface.
#[test]
fn inner_rectangle_resolves_only_itself() {
    one_region(64, 64, [10, 12, 41, 37], "inner 31x25 at (10, 12)");
}

/// (b) a rectangle touching the right and top edges (GL's origin is the
/// bottom left, so y1 is the height).
#[test]
fn rectangle_on_the_right_and_top_edges() {
    one_region(64, 64, [40, 30, 64, 64], "24x34 at the right and top edges");
}

/// (c) an odd-sized rectangle over the 32x32 tile boundaries of 100x70.
#[test]
fn odd_rectangle_straddling_tiles() {
    one_region(100, 70, [29, 31, 71, 66], "42x35 over the tile boundaries of 100x70");
}

/// (c) a one-pixel-wide column and a one-pixel row, on the tile boundaries.
#[test]
fn single_row_and_column() {
    one_region(100, 70, [31, 0, 32, 70], "the column x = 31");
    one_region(100, 70, [0, 32, 100, 33], "the row y = 32");
}

/// (d) two different regions one after another into one destination: the
/// union is resolved, the rest is still the sentinel.
#[test]
fn two_regions_one_after_another() {
    let _g = context();
    let (w, h) = (100, 70);
    let src = seeded_4x(w, h);
    let want = reference(&src);
    let dst = sentinel_dst(&src);
    let (a, b) = ([3, 5, 40, 33], [35, 30, 99, 69]);
    assert_eq!(resolve(&src, &dst, a), GL_NO_ERROR);
    expect_regions(&read_all(&dst), &want, w as usize, &[a], "the first region");
    assert_eq!(resolve(&src, &dst, b), GL_NO_ERROR);
    expect_regions(&read_all(&dst), &want, w as usize, &[a, b], "both regions (they overlap)");
}

/// (e) the source survives region resolves: a whole resolve after them still
/// gives the reference.
#[test]
fn source_is_unchanged_by_region_resolves() {
    let _g = context();
    let src = seeded_4x(64, 64);
    let want = reference(&src);
    let dst = sentinel_dst(&src);
    assert_eq!(resolve(&src, &dst, [8, 8, 20, 20]), GL_NO_ERROR);
    let again = fbo(0, 64, 64);
    assert_eq!(resolve(&src, &again, [0, 0, 64, 64]), GL_NO_ERROR);
    assert!(read_all(&again) == want, "the source changed");
}
