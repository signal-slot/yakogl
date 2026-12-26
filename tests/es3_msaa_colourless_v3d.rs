// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A 4x draw with no colour target (a depth-only, stencil-only or
//! depth/stencil-only 4x framebuffer object) on the V3D 4.2 with `msaa-fbo`,
//! through the GL API, the real GL core and the real V3D back end on the
//! host (plan #592, item fix-colourless-msaa-draw; RC8, issue #339).
//!
//! The back end refused such a draw by name ("4x multisampling with no
//! colour target", -ENOTSUP, GL_INVALID_OPERATION), and so did the job
//! builder (`v3d_job_begin` with `msaa` and address 0). Now the draw is one
//! 4x job at address 0, Mesa's job with nr_cbufs 0 and msaa: RT 0
//! configured but never loaded or stored and keeping no samples
//! (`ms_address` 0), the depth/stencil buffers 4x ones, stored with every
//! sample; their resolves read sample 0 (`zs_msaa_sample0`), the path a 4x
//! framebuffer with a colour attachment takes. The control list the real
//! job builder writes for it is tools/v3d/job_check.c part 18 (c) and (d),
//! against Mesa's decoder.
//!
//! The rig is tests/es3_s8_msaa_v3d.rs's: the job builder stood in for, its
//! "GPU" leaving a distinct word per sample in every job that stores its
//! depth/stencil. Which sample the TLB stores where is BOARD-UNVERIFIED (no
//! reTerminal or Pi 4 run of this commit).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_msaa_colourless_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo
#![cfg(all(
    feature = "host-test",
    feature = "gpu-v3d",
    feature = "shaderc-online",
    feature = "msaa-fbo",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]
/* the fakes and trampolines take the C functions' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};

use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::names::{self, Kind};
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::*;
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- the real layout code, built from driver/src/v3d/v3d_tex.c ------------- */

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `driver/src/v3d/v3d_tex.c` and the Mesa tiling it includes, as a shared
/// object of this test's own; its symbols are reached through the handle
/// only (RTLD_LOCAL), so the trampolines below are the ones the library
/// links.
fn lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_msaa_colourless_v3d");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_tex-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object */
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args(["driver/src/v3d/v3d_tex.c", "driver/src/v3d/v3d_tiling_mesa.c", "-lm", "-o"])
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

/* The signatures are src/v3d/ffi.rs's. Kept as written: a macro call wider
 * than the width is wrapped by some rustfmt releases and left by others. */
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
    trampoline!(v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool);
    trampoline!(v3d_tex_pack_sampler(out: *mut u8, s: *const V3dSampler) -> bool);
    trampoline!(v3d_tex_pack_sampler_compare(out: *mut u8, s: *const V3dSampler, compare_op: u32) -> bool);
}

/* ---- the job builder, stood in for (driver/src/v3d/v3d_job.c) -------------- */

#[derive(Clone, Debug)]
struct SeenJob {
    target: V3dJobTarget,
    clear: Option<V3dJobClear>,
    draws: u32,
}

static JOBS: Mutex<Vec<SeenJob>> = Mutex::new(Vec::new());

fn jobs() -> MutexGuard<'static, Vec<SeenJob>> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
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
    jobs().push(SeenJob { target: t, clear: None, draws: 0 });
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, _d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job.
    let j = unsafe { &mut *j };
    j.draws += 1;
    // SAFETY: the job's BCL is live.
    unsafe { (*j.bcl).used += 120 };
    if let Some(job) = jobs().last_mut() {
        job.draws += 1;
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
    // SAFETY: the backend passes its live job and clear.
    let (j, c) = unsafe { (&mut *j, *c) };
    // SAFETY: the job's lists are live.
    unsafe {
        (*j.bcl).used += 1;
        (*j.rcl).used = 200;
    }
    if let Some(job) = jobs().last_mut() {
        job.clear = Some(c);
    }
    true
}

/// The tile-size table of v3d_frame.c (Mesa's v3d_choose_tile_size), as
/// the backend's unit tests fake it.
#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_bpp(
    width: u32,
    height: u32,
    rts: u32,
    msaa: bool,
    max_bpp: u32,
    t: *mut V3dTiling,
) {
    const SIZES: [(u32, u32); 7] = [(64, 64), (64, 32), (32, 32), (32, 16), (16, 16), (16, 8), (8, 8)];
    let idx = match rts {
        0 | 1 => 0,
        2 => 1,
        _ => 2,
    } + if msaa { 2 } else { 0 }
        + max_bpp.min(2) as usize;
    let (tw, th) = SIZES[idx];
    let tiles = V3dTiling {
        tile_w: tw,
        tile_h: th,
        tiles_x: width.div_ceil(tw),
        tiles_y: height.div_ceil(th),
        supertile_w: 1,
        supertile_h: 1,
        frame_w_supertiles: width.div_ceil(tw),
        frame_h_supertiles: height.div_ceil(th),
    };
    // SAFETY: the backend's out-parameter.
    unsafe { *t = tiles };
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling(width: u32, height: u32, t: *mut V3dTiling) {
    // SAFETY: the backend's out-parameter, passed on.
    unsafe { v3d_frame_tiling_bpp(width, height, 1, false, 0, t) }
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_rts(width: u32, height: u32, rts: u32, t: *mut V3dTiling) {
    // SAFETY: the backend's out-parameter, passed on.
    unsafe { v3d_frame_tiling_bpp(width, height, rts, false, 0, t) }
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_ms(width: u32, height: u32, rts: u32, msaa: bool, t: *mut V3dTiling) {
    // SAFETY: the backend's out-parameter, passed on.
    unsafe { v3d_frame_tiling_bpp(width, height, rts, msaa, 0, t) }
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_alloc_sizes(t: *const V3dTiling, _draws: u32, _page: u32, ta: *mut u32, ts: *mut u32) {
    // SAFETY: the backend's parameters.
    unsafe {
        let n = (*t).tiles_x * (*t).tiles_y;
        *ta = n * 128 + 8192;
        *ts = n * 256;
    }
}

/* ---- the platform and its "GPU" ---------------------------------------------- */

/// GPU addresses are 32-bit (the V3D's MMU), from here up.
const GPU_BASE: u64 = 0x0100_0000;

struct Alloc {
    /// u64 backing: every u32 view of it is aligned.
    mem: Box<[u64]>,
    size: usize,
}

#[derive(Default)]
struct Platform {
    next: u64,
    allocs: BTreeMap<u64, Alloc>,
    kicks: Vec<V3dKick>,
    log: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// The D24S8 word the "GPU" stores for sample `s` of pixel (x, y) of a 4x
/// job of fence `fence`: a depth and a stencil byte that differ per pixel,
/// per sample and per job, the stencil never 0.
fn sample_word(fence: usize, x: u32, y: u32, s: u32) -> u32 {
    let d = (x * 7 + y * 13 + s * 100_003 + fence as u32 * 1009) & 0x00ff_ffff;
    let st = 1 + (x + 3 * y + 61 * s + fence as u32) % 250;
    (d << 8) | st
}

/// The D24S8 word a 1x job of fence `fence` stores at (x, y) (the window's).
fn pixel_word(fence: usize, x: u32, y: u32) -> u32 {
    let d = (x * 5 + y * 11 + fence as u32 * 4001 + 3_000_000) & 0x00ff_ffff;
    (d << 8) | 0x3c
}

/// The resolved RGBA8 colour (R in the low byte) a 4x job of fence `fence`
/// stores at (x, y) of its colour target.
fn resolved_colour(fence: usize, x: u32, y: u32) -> [u8; 4] {
    [(x * 6) as u8, (y * 8) as u8, 0x40 | (fence as u8 & 0x3f), 0xff]
}

/// The CPU view of `n` bytes at GPU address `gpu`.
fn platform_cpu(p: &mut Platform, gpu: u64, n: usize) -> *mut u8 {
    let (base, a) = p.allocs.range_mut(..=gpu).next_back().expect("an allocation below the address");
    let off = (gpu - base) as usize;
    assert!(off + n <= a.size, "0x{gpu:x}+{n} is past its allocation");
    // SAFETY: inside the allocation.
    unsafe { (a.mem.as_mut_ptr() as *mut u8).add(off) }
}

/// The layout `zs_buf` gives a depth/stencil buffer of a `w` x `h` target:
/// 1x `v3d_tex_layout(w, h, 1, 4)`, 4x `v3d_tex_layout_msaa(w, h, 4)` (twice
/// the width and height), the UIF XOR dropped; from the real C.
fn zs_layout(w: u32, h: u32, msaa: bool) -> V3dTexLayout {
    let mut l = V3dTexLayout::default();
    // SAFETY: a live layout to fill.
    let ok = unsafe {
        if msaa {
            v3d_tex_layout_msaa(w, h, 4, &mut l)
        } else {
            v3d_tex_layout(w, h, 1, 4, &mut l)
        }
    };
    assert!(ok, "{w}x{h} (msaa {msaa}) lays out");
    if l.slices[0].tiling == V3D_TEX_TILING_UIF_XOR {
        l.slices[0].tiling = V3D_TEX_TILING_UIF_NO_XOR;
    }
    l
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        if size == 0 || size > 256 << 20 {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = GPU_BASE + p.next;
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

/// The "GPU": every job completes inside its submit. A job that stores its
/// depth/stencil leaves `sample_word` in every sample (4x: texel (2x + (s &
/// 1), 2y + (s >> 1)) of the doubled level, Mesa's placement) or
/// `pixel_word` in every pixel (1x), tiled as `zs_buf` laid the buffer out
/// (which the job's clear names); a 4x job leaves `resolved_colour` in its
/// colour target (raster, row 0 GL's y 0).
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<V3dKick>() {
        return -22;
    }
    // SAFETY: the backend's live descriptor of that size.
    let k = unsafe { *(kick as *const V3dKick) };
    let fence = with_platform(|p| {
        p.kicks.push(k);
        p.kicks.len()
    });
    let job = jobs().get(fence - 1).cloned().expect("the job this kick runs was begun and ended");
    let c = job.clear.expect("the job was ended");
    let t = job.target;
    let (w, h) = (t.width, t.height);
    /* the depth/stencil buffer (zs_*) or, with the stencil apart, the stencil
     * one (s_*: a stencil-only framebuffer's buffer, laid out the same) */
    for (store, address, format) in
        [(c.zs_store, c.zs_address, c.zs_memory_format), (c.s_store, c.s_address, c.s_memory_format)]
    {
        if !store || address == 0 {
            continue;
        }
        assert!(!c.s_s8, "no S8 buffer at 4x");
        let l = zs_layout(w, h, t.msaa);
        assert_eq!(format, l.slices[0].tiling, "the store's memory format is the layout's tiling");
        let words: Vec<u32> = if t.msaa {
            plane(2 * w, 2 * h, |sx, sy| sample_word(fence, sx / 2, sy / 2, (sx & 1) | ((sy & 1) << 1)))
        } else {
            plane(w, h, |x, y| pixel_word(fence, x, y))
        };
        let row = if t.msaa { 2 * w } else { w } * 4;
        with_platform(|p| {
            let image = platform_cpu(p, u64::from(address), l.size as usize);
            // SAFETY: the buffer's live mapping holds the laid-out level
            // (platform_cpu checked l.size bytes); `words` is its rows.
            unsafe { v3d_tex_store_level(image, &l, 0, words.as_ptr() as *const u8, row) };
        });
    }
    if t.msaa && t.address != 0 {
        assert!(t.stride >= w * 4, "{t:?}");
        with_platform(|p| {
            let raster = platform_cpu(p, u64::from(t.address), (t.stride * (h - 1) + w * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let px = resolved_colour(fence, x, y);
                    // SAFETY: pixel (x, y) of the raster checked above.
                    unsafe {
                        core::ptr::copy_nonoverlapping(px.as_ptr(), raster.add((y * t.stride + x * 4) as usize), 4)
                    };
                }
            }
        });
    }
    fence as i64
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.kicks.len() as i64)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{
        OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_VPM_BYTES,
    };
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
    if what == OSAL_QUERY_V3D_JOB_OPEN && out_sz == 4 {
        return 0;
    }
    if what == OSAL_QUERY_V3D_BIN_POOL {
        return -61; /* ENODATA, as zephyr_v3d.c answers before the first job */
    }
    -22
}

/// The library logs every line as `log("%s", line)` (`osal::log_str`).
unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the library passes a NUL-terminated line.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    with_platform(|p| p.log.push(s));
}

type LogFn = unsafe extern "C" fn(*const c_char, ...);

unsafe extern "C" fn p_init(_platform_arg: *mut c_void) -> i32 {
    0
}

/// The platform's table (made once, at run time: the log hook is a cast).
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

/* ---- the context ------------------------------------------------------------- */

/// The window's size; dEQP's quad and FBO are min(128, the window).
const W: u32 = 40;
const H: u32 = 30;

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

/// The one context and backend of the file, set up once; the tests take
/// turns. dEQP's surface is a pbuffer, so the window is stored bottom-up.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            CTX = context::gl_context_create(W, H);
            assert!(!CTX.is_null(), "{:?}", logs());
        }
    });
    let c = context::current().expect("a current context");
    c.default_y_up = true;
    // SAFETY: plain GL calls; the state the cases change, put back.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
        glDisable(GL_BLEND);
        glDepthFunc(GL_LESS);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    g
}

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn err() -> GLenum {
    // SAFETY: plain GL calls; the queue is drained.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
}

/// A `w` x `h` plane (row-major) of `f(x, y)`.
fn plane<T>(w: u32, h: u32, f: impl Fn(u32, u32) -> T) -> Vec<T> {
    (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| f(x, y)).collect()
}

/// The id the back end keeps the window's depth and stencil under (the
/// formula of gl/draw.rs).
fn ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

/* ---- the program and the draws ---------------------------------------------- */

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

/// dEQP's FlatColorShader: a position attribute and a uniform colour.
fn flat_program() -> (GLuint, GLint) {
    let v =
        shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 a_position;\nvoid main() { gl_Position = a_position; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision highp float;\nuniform vec4 u_color;\nlayout(location = 0) out vec4 o;\nvoid main() { o = u_color; }\n",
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
        glUseProgram(p);
        let loc = glGetUniformLocation(p, c"u_color".as_ptr());
        assert!(loc >= 0);
        (p, loc)
    }
}

/// sglr::drawQuad of the full frame: z0 at the lower left corner, z1 at the
/// upper right, their mean at the other two; colour `rgba`.
fn draw_quad(loc: GLint, rgba: [f32; 4], z0: f32, z1: f32) {
    let zm = (z0 + z1) / 2.0;
    let xyz: [f32; 24] = [
        -1.0, -1.0, z0, 1.0, -1.0, 1.0, zm, 1.0, 1.0, -1.0, zm, 1.0, //
        -1.0, 1.0, zm, 1.0, 1.0, 1.0, z1, 1.0, 1.0, -1.0, zm, 1.0,
    ];
    // SAFETY: plain GL calls; the vertices live for the draw (client
    // memory is read at the draw).
    unsafe {
        glUniform4f(loc, rgba[0], rgba[1], rgba[2], rgba[3]);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, xyz.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }
}

/* ---- the cases --------------------------------------------------------------- */

const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;

/// A D24 value as the back end resolves it into a float.
const UNORM: f32 = 16_777_215.0;

/// A 4x FBO whose one attachment is a renderbuffer of `format` at
/// `attachment` (no colour attachment), cleared and drawn once with the
/// depth test (`GL_ALWAYS`, writes on) and, for a stencil format, stencil
/// REPLACE. Returns the FBO, the renderbuffer, the fence of the one 4x job,
/// and that job.
fn draw_colourless_4x(loc: GLint, format: GLenum, attachment: GLenum) -> (GLuint, GLuint, usize, SeenJob) {
    let (mut fbo, mut rb) = (0, 0);
    let has_depth = format != GL_STENCIL_INDEX8;
    let has_stencil = matches!(format, GL_STENCIL_INDEX8 | GL_DEPTH24_STENCIL8 | GL_DEPTH32F_STENCIL8);
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, format, W as i32, H as i32);
        assert_eq!(glGetError(), GL_NO_ERROR);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, attachment, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        let mut samples: GLint = 0;
        glGetIntegerv(GL_SAMPLES, &mut samples);
        assert_eq!(samples, 4, "the framebuffer is 4x");
        glClear((if has_depth { DEPTH } else { 0 }) | (if has_stencil { STENCIL } else { 0 }));
        if has_depth {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_ALWAYS);
        }
        if has_stencil {
            glEnable(GL_STENCIL_TEST);
            glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
            glStencilFunc(GL_ALWAYS, 1, 0xff);
        }
    }
    let refused = v3d_refused_draws();
    let first = jobs().len();
    draw_quad(loc, [1.0, 0.0, 0.0, 1.0], 0.25, 0.75);
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
        glDepthFunc(GL_LESS);
    }
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    assert_eq!(v3d_refused_draws(), refused, "the draw is not refused: {:?}", logs());
    assert!(!logs().iter().any(|l| l.contains("4x multisampling with no colour target")), "{:?}", logs());
    let (fence, job) = {
        let js = jobs();
        let ms: Vec<_> = (first..js.len()).filter(|&i| js[i].target.msaa).collect();
        assert_eq!(ms.len(), 1, "one 4x job: {:?}", &js[first..]);
        (ms[0] + 1, js[ms[0]].clone())
    };
    (fbo, rb, fence, job)
}

/// What the back end hands the job builder for a colourless 4x draw: 4x,
/// address 0, RT 0 alone and keeping no samples, no render image, untyped;
/// the drawn quad in it; the depth/stencil buffer (`zs_*`, or the stencil's
/// own `s_*`) stored at 4x (the stand-in "GPU" checked its memory format
/// against the 4x layout).
fn assert_colourless_4x_job(job: &SeenJob, stencil_apart: bool) {
    let t = job.target;
    assert!(t.msaa, "{t:?}");
    assert_eq!((t.address, t.ms_address), (0, 0), "no colour buffer, no RT 0 samples: {t:?}");
    assert!(t.rts <= 1 && t.rt.iter().all(|r| r.address == 0 && r.ms_address == 0), "RT 0 alone: {t:?}");
    assert_eq!((t.uif_address, t.uif_only, t.uif_load, t.typed), (0, false, false, false), "{t:?}");
    assert_eq!((t.width, t.height), (W, H), "{t:?}");
    assert_eq!(job.draws, 1, "the quad is drawn in the job");
    let c = job.clear.expect("the job ended");
    if stencil_apart {
        assert!(c.zs_address == 0 && c.s_address != 0 && c.s_store && !c.s_s8, "the stencil's own 4x buffer: {c:?}");
    } else {
        assert!(c.zs_address != 0 && c.zs_store, "the 4x depth/stencil buffer is stored: {c:?}");
    }
}

fn delete(fbo: GLuint, rb: GLuint) {
    // SAFETY: names the case made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteRenderbuffers(1, &rb);
        glUseProgram(0);
    }
}

/// A 4x DEPTH_COMPONENT24 renderbuffer alone: the draw is one colourless 4x
/// job, and the depth it resolves to is sample 0 of each pixel.
#[test]
fn a_4x_depth_only_draw_is_drawn_and_resolves_sample_0() {
    let _g = rig();
    let (_prog, loc) = flat_program();
    let (fbo, rb, fence, job) = draw_colourless_4x(loc, GL_DEPTH_COMPONENT24, GL_DEPTH_ATTACHMENT);
    assert_colourless_4x_job(&job, false);
    let id = ds_id(rb);
    let mut depth = vec![-1.0f32; (W * H) as usize];
    // SAFETY: `H` rows of `W` floats; every job completed.
    unsafe {
        assert_eq!(v3d_depth_resolve(id, depth.as_mut_ptr(), W, H, W), 0, "{:?}", logs());
    }
    for y in 0..H {
        for x in 0..W {
            let s0 = sample_word(fence, x, y, 0);
            assert_eq!(depth[(y * W + x) as usize], (s0 >> 8) as f32 / UNORM, "depth at ({x}, {y})");
        }
    }
    delete(fbo, rb);
}

/// A 4x STENCIL_INDEX8 renderbuffer alone (no colour renderbuffer beside
/// it, unlike tests/es3_s8_msaa_v3d.rs): one colourless 4x job storing the
/// stencil's own 4x buffer, and the stencil it resolves to is sample 0.
#[test]
fn a_4x_stencil_only_draw_is_drawn_and_resolves_sample_0() {
    let _g = rig();
    let (_prog, loc) = flat_program();
    let (fbo, rb, fence, job) = draw_colourless_4x(loc, GL_STENCIL_INDEX8, GL_STENCIL_ATTACHMENT);
    assert_colourless_4x_job(&job, true);
    let id = ds_id(rb);
    let mut stencil = vec![0xeeu8; (W * H) as usize];
    // SAFETY: `H` rows of `W` bytes; every job completed.
    unsafe {
        assert_eq!(v3d_stencil_resolve(id, stencil.as_mut_ptr(), W, H, W), 0, "{:?}", logs());
    }
    for y in 0..H {
        for x in 0..W {
            let s0 = sample_word(fence, x, y, 0);
            assert_eq!(u32::from(stencil[(y * W + x) as usize]), s0 & 0xff, "stencil at ({x}, {y})");
        }
    }
    delete(fbo, rb);
}

/// A 4x DEPTH24_STENCIL8 renderbuffer alone: one colourless 4x job storing
/// its one 4x D24S8 buffer; depth and stencil both resolve to sample 0.
#[test]
fn a_4x_depth_stencil_only_draw_is_drawn_and_resolves_sample_0() {
    let _g = rig();
    let (_prog, loc) = flat_program();
    let (fbo, rb, fence, job) = draw_colourless_4x(loc, GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT);
    assert_colourless_4x_job(&job, false);
    let id = ds_id(rb);
    let mut depth = vec![-1.0f32; (W * H) as usize];
    let mut stencil = vec![0xeeu8; (W * H) as usize];
    // SAFETY: `H` rows of `W` elements; every job completed.
    unsafe {
        assert_eq!(v3d_depth_resolve(id, depth.as_mut_ptr(), W, H, W), 0, "{:?}", logs());
        assert_eq!(v3d_stencil_resolve(id, stencil.as_mut_ptr(), W, H, W), 0, "{:?}", logs());
    }
    for y in 0..H {
        for x in 0..W {
            let i = (y * W + x) as usize;
            let s0 = sample_word(fence, x, y, 0);
            assert_eq!(depth[i], (s0 >> 8) as f32 / UNORM, "depth at ({x}, {y})");
            assert_eq!(u32::from(stencil[i]), s0 & 0xff, "stencil at ({x}, {y})");
        }
    }
    delete(fbo, rb);
}

/// dEQP's shape (fbo.msaa.4_samples.depth*, multisample.fbo_4_samples
/// depth/stencil passes): a depth-only 4x pass, then its depth blitted into
/// a single-sample DEPTH24_STENCIL8 FBO. No GL error, and the target holds
/// sample 0 of the 4x pass.
#[test]
fn a_4x_depth_only_pass_blits_its_depth() {
    let _g = rig();
    let (_prog, loc) = flat_program();
    let (fbo, rb, fence, job) = draw_colourless_4x(loc, GL_DEPTH24_STENCIL8, GL_DEPTH_STENCIL_ATTACHMENT);
    assert_colourless_4x_job(&job, false);
    let (mut dfbo, mut drb) = (0, 0);
    // SAFETY: plain GL calls; room for the names.
    unsafe {
        glGenRenderbuffers(1, &mut drb);
        glBindRenderbuffer(GL_RENDERBUFFER, drb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, W as i32, H as i32);
        glGenFramebuffers(1, &mut dfbo);
        glBindFramebuffer(GL_FRAMEBUFFER, dfbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, drb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fbo);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dfbo);
        glBlitFramebuffer(0, 0, W as i32, H as i32, 0, 0, W as i32, H as i32, DEPTH | STENCIL, GL_NEAREST);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    let id = ds_id(drb);
    let mut depth = vec![-1.0f32; (W * H) as usize];
    let mut stencil = vec![0xeeu8; (W * H) as usize];
    // SAFETY: `H` rows of `W` elements.
    unsafe {
        assert_eq!(v3d_depth_resolve(id, depth.as_mut_ptr(), W, H, W), 0, "{:?}", logs());
        assert_eq!(v3d_stencil_resolve(id, stencil.as_mut_ptr(), W, H, W), 0, "{:?}", logs());
    }
    for y in 0..H {
        for x in 0..W {
            let i = (y * W + x) as usize;
            let s0 = sample_word(fence, x, y, 0);
            assert_eq!(depth[i], (s0 >> 8) as f32 / UNORM, "blitted depth at ({x}, {y})");
            assert_eq!(u32::from(stencil[i]), s0 & 0xff, "blitted stencil at ({x}, {y})");
        }
    }
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &dfbo);
        glDeleteRenderbuffers(1, &drb);
    }
    delete(fbo, rb);
}
