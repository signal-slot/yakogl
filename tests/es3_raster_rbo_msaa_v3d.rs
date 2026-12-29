// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Points, lines and triangles rasterized into a 4x renderbuffer on the V3D,
//! and the coverage states over them (plan #592 item fix-raster-rbo-msaa,
//! RC8: dEQP-GLES3.functional.rasterization.fbo.rbo_multisample_4 / _max and
//! multisample.fbo_4_samples / fbo_max_samples), through the GL API, the
//! real GL core and the real V3D back end (`draw_call`), on the host.
//! HOST-ONLY: nothing here ran on a Pi 4 or reTerminal.
//!
//! The harness is tests/es3_msaa_v3d_coverage.rs's (which covers triangles
//! and the coverage states over a triangle): the job builder is stood in
//! for, the tile rule is the real driver/src/v3d/v3d_frame.c. The stand-in
//! records, per draw, the job's tile configuration (`V3dJobTarget::msaa`),
//! the draw's primitive, `V3dJobState::sample_mask` and `line_width`.
//!
//! What the dEQP cases ask of the API before they draw, and what this file
//! pins (Mesa's v3d, v3dx_emit.c, as the reference for the job words):
//!
//! - GL_MAX_SAMPLES and glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8,
//!   GL_SAMPLES) name 4 (the cases' `_max` and `fbo_max_samples` size their
//!   storage by them); GL_SAMPLES / GL_SAMPLE_BUFFERS read 4 / 1 with the 4x
//!   framebuffer bound (multisample.fbo_* read GL_SAMPLES);
//! - GL_POINTS (gl_PointSize from a uniform, as the cases' shader), GL_LINES,
//!   GL_LINE_STRIP, GL_LINE_LOOP and wide lines into a 4x renderbuffer are
//!   each one draw of their own primitive into a 4x job (Mesa: rasterizer
//!   oversample on, CFG_BITS; the LINE_WIDTH word carries glLineWidth's
//!   value, DIAMOND_EXIT lines: GL ES has no line smoothing), with the full
//!   mask 0xf (SAMPLE_STATE: the mask in a 4x job);
//! - glSampleCoverage(0.5, false / true) over points and lines: mask 0b0011 /
//!   0b1100, as over a triangle; coverage 0 draws nothing (ES 3.0 4.1.3);
//! - the multisample cases' 4x colour plus 4x GL_DEPTH24_STENCIL8: still a 4x
//!   job for every primitive.
//!
//! What a host test cannot see: the rasterized samples and the resolve
//! (the pixels), and alpha to coverage, which the V3D refuses by name
//! (tests/es3_msaa_v3d_coverage.rs pins that gap). BOARD-UNVERIFIED.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_raster_rbo_msaa_v3d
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
    /// `V3dJobState::sample_mask` of each draw the job builder was handed.
    masks: Vec<u32>,
    /// `V3dJobDraw::prim` of each draw the job builder was handed.
    prims: Vec<u32>,
    /// `V3dJobState::line_width` of each draw the job builder was handed.
    widths: Vec<f32>,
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
    masks: Vec::new(),
    prims: Vec::new(),
    widths: Vec::new(),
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
        seen(|s| {
            s.draws.push(d.count);
            s.masks.push((*d.st).sample_mask);
            s.prims.push(d.prim);
            s.widths.push((*d.st).line_width);
        });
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

/* ---- the program ------------------------------------------------------- */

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

/// The program every draw uses: dEQP's rasterization shape (the vertex
/// shader writes gl_PointSize for every primitive, from a uniform), one
/// constant output; made once.
fn program() -> GLuint {
    static P: OnceLock<GLuint> = OnceLock::new();
    *P.get_or_init(|| {
        let v = shader(
            GL_VERTEX_SHADER,
            "#version 300 es\nin vec4 p;\nuniform float u_pointSize;\n\
             void main() { gl_Position = p; gl_PointSize = u_pointSize; }\n",
        );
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

/* ---- framebuffers and the draw ------------------------------------------ */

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
        }
    }
}

/// A `w`x`h` RGBA8 framebuffer object of `samples`, with a GL_DEPTH24_STENCIL8
/// renderbuffer of as many samples when `ds` (the multisample cases' shape),
/// left bound.
fn fbo(samples: GLsizei, w: GLsizei, h: GLsizei, ds: bool) -> Fbo {
    let mut fb = 0;
    let mut rbs = vec![0; if ds { 2 } else { 1 }];
    // SAFETY: room for the names; plain GL calls.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(rbs.len() as GLsizei, rbs.as_mut_ptr());
        glBindRenderbuffer(GL_RENDERBUFFER, rbs[0]);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, w, h);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rbs[0]);
        if ds {
            glBindRenderbuffer(GL_RENDERBUFFER, rbs[1]);
            glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_DEPTH24_STENCIL8, w, h);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rbs[1]);
        }
        assert_eq!(err(), GL_NO_ERROR, "{w}x{h} at {samples} samples");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{w}x{h} at {samples}");
    }
    Fbo { fb, rbs }
}

/// The shapes the cases draw, in clip space (x, y, z, w per vertex).
const POINTS: [f32; 12] = [-0.5, -0.5, 0.0, 1.0, 0.25, 0.5, 0.0, 1.0, 0.5, -0.25, 0.0, 1.0];
const LINES: [f32; 16] = [-0.9, -0.8, 0.0, 1.0, 0.8, 0.7, 0.0, 1.0, -0.6, 0.9, 0.0, 1.0, 0.7, -0.9, 0.0, 1.0];
const TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

/// Into the bound draw framebuffer: `mode` over `verts`, points of size
/// `point`, flushed. The job builder's record, and the GL error of the draw
/// (the queue is drained).
fn draw_any(mode: GLenum, verts: &[f32], point: f32, w: GLsizei, h: GLsizei) -> (Seen, GLenum) {
    seen(|s| *s = Seen::default());
    // SAFETY: `verts` outlives the draw (glFinish below); plain GL calls.
    unsafe {
        glViewport(0, 0, w, h);
        glUseProgram(program());
        let loc = glGetUniformLocation(program(), c"u_pointSize".as_ptr());
        assert!(loc >= 0, "u_pointSize is active");
        glUniform1f(loc, point);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(mode, 0, (verts.len() / 4) as GLsizei);
        glFinish();
    }
    let s = seen(core::mem::take);
    let e = err();
    let errors = core::mem::take(&mut *MODEL_ERRORS.lock().unwrap_or_else(|e| e.into_inner()));
    assert!(errors.is_empty(), "the stand-in tile buffer: {errors:?}");
    (s, e)
}

/// What one draw left: the job's `msaa` (tile configuration), the draw's
/// primitive, sample mask and line width, and the samples and answer the
/// back end saw.
#[derive(Debug, PartialEq)]
struct Out {
    msaa: bool,
    prim: u32,
    mask: u32,
    width: f32,
    samples: u8,
    rc: i32,
}

/// A draw that must have been recorded, as one draw of one job.
fn drawn(mode: GLenum, verts: &[f32], point: f32) -> Out {
    let (s, e) = draw_any(mode, verts, point, 16, 16);
    assert_eq!(e, GL_NO_ERROR, "{:?}", s.log);
    let d = s.gl.iter().rev().find(|d| d.draws).expect("the draw reached the back end");
    assert!(d.id.0 != 0 && d.id.1 != 0, "the draw names its target: {d:?}");
    assert_eq!(s.masks.len(), 1, "one draw reached the job builder: {:?}", s.log);
    let t = s.jobs.last().expect("the draw made a job");
    Out { msaa: t.msaa, prim: s.prims[0], mask: s.masks[0], width: s.widths[0], samples: d.samples, rc: d.rc }
}

/// Every state this file changes back at its default.
fn reset() {
    // SAFETY: plain GL calls.
    unsafe {
        glDisable(GL_SAMPLE_COVERAGE);
        glDisable(GL_SAMPLE_ALPHA_TO_COVERAGE);
        glSampleCoverage(1.0, 0);
        glLineWidth(1.0);
    }
}

/// Run `f` with the state restored afterwards.
fn with_reset<R>(f: impl FnOnce() -> R) -> R {
    struct G;
    impl Drop for G {
        fn drop(&mut self) {
            reset();
        }
    }
    let _g = G;
    reset();
    f()
}

/// One primitive of every kind the cases draw: (GL mode, its V3D code,
/// vertices, point size).
fn shapes() -> [(GLenum, u32, &'static [f32], f32); 6] {
    [
        (GL_POINTS, V3D_PRIM_POINTS, &POINTS, 1.0),
        (GL_POINTS, V3D_PRIM_POINTS, &POINTS, 5.0),
        (GL_LINES, V3D_PRIM_LINES, &LINES, 1.0),
        (GL_LINE_STRIP, V3D_PRIM_LINE_STRIP, &LINES, 1.0),
        (GL_LINE_LOOP, V3D_PRIM_LINE_LOOP, &LINES, 1.0),
        (GL_TRIANGLES, V3D_PRIM_TRIANGLES, &TRI, 1.0),
    ]
}

fn four(prim: u32) -> Out {
    Out { msaa: true, prim, mask: 0xf, width: 1.0, samples: 4, rc: 0 }
}

fn get_int(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one GLint out-parameter.
    unsafe { glGetIntegerv(pname, &mut v) };
    assert_eq!(err(), GL_NO_ERROR, "glGetIntegerv({pname:#x})");
    v
}

#[test]
fn the_sample_counts_the_cases_ask_for_name_four() {
    let _g = context();
    assert_eq!(get_int(GL_MAX_SAMPLES), 4);
    let (mut n, mut first) = (-1, -1);
    // SAFETY: room for the one count and the one sample count asked.
    unsafe {
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_NUM_SAMPLE_COUNTS, 1, &mut n);
        glGetInternalformativ(GL_RENDERBUFFER, GL_RGBA8, GL_SAMPLES, 1, &mut first);
    }
    assert_eq!(err(), GL_NO_ERROR);
    assert!(n >= 1, "GL_NUM_SAMPLE_COUNTS {n}");
    assert_eq!(first, 4, "the largest count first (ES 3.0 6.1.15)");
    let f = fbo(get_int(GL_MAX_SAMPLES), 16, 16, true);
    assert_eq!((get_int(GL_SAMPLES), get_int(GL_SAMPLE_BUFFERS)), (4, 1), "with the 4x framebuffer bound");
    drop(f);
    let one = fbo(0, 16, 16, false);
    assert_eq!((get_int(GL_SAMPLES), get_int(GL_SAMPLE_BUFFERS)), (0, 0), "with a 1x framebuffer bound");
    drop(one);
}

#[test]
fn points_lines_and_triangles_into_a_4x_renderbuffer_are_4x_jobs_with_the_full_mask() {
    let _g = context();
    with_reset(|| {
        for ds in [false, true] {
            let _f = fbo(4, 16, 16, ds);
            for (mode, prim, verts, point) in shapes() {
                assert_eq!(drawn(mode, verts, point), four(prim), "mode {mode:#x}, point {point}, ds {ds}");
            }
        }
    });
}

#[test]
fn a_max_samples_renderbuffer_draws_as_the_4x_one() {
    let _g = context();
    with_reset(|| {
        let _f = fbo(get_int(GL_MAX_SAMPLES), 16, 16, false);
        for (mode, prim, verts, point) in shapes() {
            assert_eq!(drawn(mode, verts, point), four(prim), "mode {mode:#x}");
        }
    });
}

#[test]
fn wide_lines_into_a_4x_renderbuffer_carry_their_width() {
    let _g = context();
    with_reset(|| {
        let mut range = [0.0f32; 2];
        // SAFETY: two floats out; plain GL call.
        unsafe { glGetFloatv(GL_ALIASED_LINE_WIDTH_RANGE, range.as_mut_ptr()) };
        assert_eq!(err(), GL_NO_ERROR);
        assert!(range[0] <= 1.0 && range[1] >= 1.0, "{range:?}");
        let wide = range[1].min(5.0);
        let _f = fbo(4, 16, 16, false);
        for (mode, prim) in [(GL_LINES, V3D_PRIM_LINES), (GL_LINE_STRIP, V3D_PRIM_LINE_STRIP)] {
            // SAFETY: plain GL call.
            unsafe { glLineWidth(wide) };
            assert_eq!(drawn(mode, &LINES, 1.0), Out { width: wide, ..four(prim) }, "mode {mode:#x}");
        }
    });
}

#[test]
fn sample_coverage_over_points_and_lines_selects_the_samples_as_over_a_triangle() {
    let _g = context();
    with_reset(|| {
        let _f = fbo(4, 16, 16, true);
        for (mode, prim, verts, point) in shapes() {
            // SAFETY: plain GL calls.
            unsafe {
                glEnable(GL_SAMPLE_COVERAGE);
                glSampleCoverage(0.5, 0);
            }
            assert_eq!(drawn(mode, verts, point), Out { mask: 0b0011, ..four(prim) }, "mode {mode:#x}");
            // SAFETY: plain GL calls.
            unsafe { glSampleCoverage(0.25, 1) };
            assert_eq!(drawn(mode, verts, point), Out { mask: 0b1110, ..four(prim) }, "mode {mode:#x}");
            // SAFETY: plain GL calls.
            unsafe { glSampleCoverage(0.75, 0) };
            assert_eq!(drawn(mode, verts, point), Out { mask: 0b0111, ..four(prim) }, "mode {mode:#x}");
            // SAFETY: plain GL call.
            unsafe { glDisable(GL_SAMPLE_COVERAGE) };
            assert_eq!(drawn(mode, verts, point), four(prim), "coverage off, mode {mode:#x}");
        }
    });
}

#[test]
fn an_empty_coverage_over_points_and_lines_draws_nothing() {
    let _g = context();
    with_reset(|| {
        let _f = fbo(4, 16, 16, false);
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SAMPLE_COVERAGE);
            glSampleCoverage(0.0, 0);
        }
        for (mode, _, verts, point) in shapes() {
            let (s, e) = draw_any(mode, verts, point, 16, 16);
            assert_eq!(e, GL_NO_ERROR, "{:?}", s.log);
            assert!(s.masks.is_empty(), "mode {mode:#x}: no draw reached the job builder: {:?}", s.masks);
        }
        // SAFETY: plain GL call.
        unsafe { glSampleCoverage(1.0, 1) };
        for (mode, _, verts, point) in shapes() {
            let (s, e) = draw_any(mode, verts, point, 16, 16);
            assert_eq!(e, GL_NO_ERROR, "{:?}", s.log);
            assert!(s.masks.is_empty(), "inverted 1.0, mode {mode:#x}: {:?}", s.masks);
        }
    });
}

#[test]
fn points_and_lines_into_a_1x_renderbuffer_ignore_the_coverage_state() {
    let _g = context();
    with_reset(|| {
        let _f = fbo(0, 16, 16, false);
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SAMPLE_COVERAGE);
            glSampleCoverage(0.5, 0);
        }
        for (mode, prim, verts, point) in shapes() {
            let one = Out { msaa: false, prim, mask: 0xf, width: 1.0, samples: 1, rc: 0 };
            assert_eq!(drawn(mode, verts, point), one, "mode {mode:#x}");
        }
    });
}
