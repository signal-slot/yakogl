// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An EGLImage made from a texture that was rendered into, on the V3D 4.2
//! back end: reader 13 of docs/notes/v3d-lazy-raster.md.
//!
//! The jobs into a sampled render target store its render image alone, so
//! the GL core's storage is stale, and the storage is what an EGLImage
//! shares. `eglCreateImage` has to bring it up to date (level 0, and a mipmap
//! chain the TFU made), and from then on no image of the back end's own may
//! stand for the texture: the siblings reach the storage by other names.
//! Checked here:
//!
//! - the storage holds the newest render as soon as the image exists, with
//!   the render submitted or still in the open job, and the sibling reads
//!   and samples it;
//! - a render into the source afterwards stores the storage itself, and the
//!   sibling samples it;
//! - a render or an upload through the sibling is what the source samples;
//! - the levels the TFU made are in the storage.
//!
//! The rig is the one of tests/v3d_lazy_raster_readers.rs (the real back end,
//! GL core and v3d_tex.c, GPU memory is host memory, the job builder stood in
//! for, a stand-in GPU that follows the job's loads and stores), with the
//! context made through EGL. Its GPU also keeps the texels a draw samples
//! (`sampled`), untiled from the image the draw's texture state names.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_eglimage_back
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(all(
    feature = "host-test",
    feature = "gpu-v3d",
    feature = "shaderc-online",
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]
/* the stand-ins take the C functions' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

/// The texels and the filter of tests/v3d_lazy_raster_readers.rs.
pub mod common {
    /// Texel (x, y) of the render of frame `phase`: every channel a different
    /// ramp, so no average comes out right by accident.
    pub fn texel(phase: u32, x: u32, y: u32) -> [u8; 4] {
        [
            (x * 3 + phase * 29) as u8,
            (y * 5 + phase * 7) as u8,
            ((x ^ y) * 11 + phase) as u8,
            (255 - ((x + y) & 63)) as u8,
        ]
    }

    /// Level 0 of frame `phase`: `h` rows of `w` texels, no padding.
    pub fn level0(phase: u32, w: u32, h: u32) -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).flat_map(move |x| texel(phase, x, y))).collect()
    }

    /// One level of `w` x `h` RGBA8 texels into the next, as the GL core's
    /// glGenerateMipmap filters 8-bit channels: each side halved (rounded
    /// down) unless it is 1, the box two texels along a halved side and one
    /// along a side of 1, the sum's average rounded half up.
    pub fn box_level(src: &[u8], w: u32, h: u32) -> Vec<u8> {
        let (dw, dh) = ((w / 2).max(1), (h / 2).max(1));
        let (sx, sy) = (if w > 1 { 2 } else { 1 }, if h > 1 { 2 } else { 1 });
        let mut out = Vec::with_capacity((dw * dh * 4) as usize);
        for y in 0..dh {
            for x in 0..dw {
                for c in 0..4 {
                    let sum: u32 = (0..sy)
                        .flat_map(|j| (0..sx).map(move |i| (j, i)))
                        .map(|(j, i)| u32::from(src[(((y * sy + j) * w + x * sx + i) * 4 + c) as usize]))
                        .sum();
                    out.push(((sum + sx * sy / 2) / (sx * sy)) as u8);
                }
            }
        }
        out
    }
}

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};

use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf, OsalV3dTfu, OsalV3dTfuQueue};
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("eglimage_back_v3d");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_tex-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object: a host
         * whose /tmp is full must not fail the check */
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
/// (src/v3d/ffi.rs), each handed to the real C. `v3d_tex_pack_state` also
/// records the state it packed, by the record's address, for the checks.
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
 * than the width is wrapped by some rustfmt releases and left by others, so
 * the gate's `cargo fmt --check` must not depend on the host's release. */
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
}

/// Every texture state packed, by the record's CPU address.
static STATES: Mutex<Vec<(usize, V3dTexState)>> = Mutex::new(Vec::new());

#[no_mangle]
unsafe extern "C" fn v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool {
    // SAFETY: the C function's signature.
    let f: unsafe extern "C" fn(*mut u8, *const V3dTexState) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_pack_state")) };
    // SAFETY: the library's call, passed on; `s` is its live state.
    let ok = unsafe { f(out, s) };
    if ok {
        // SAFETY: the backend's live state.
        STATES.lock().unwrap_or_else(|e| e.into_inner()).push((out as usize, unsafe { *s }));
    }
    ok
}

/* ---- the job builder, stood in for (driver/src/v3d/v3d_job.c) -------------- */

#[derive(Clone, Debug)]
struct SeenJob {
    target: V3dJobTarget,
    clear: Option<V3dJobClear>,
    /// The FS texture records of each draw, in order.
    tmu: Vec<Vec<V3dJobTmu>>,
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
    /* v3d_job_begin's rule: the image-only store and the image load
     * need an image */
    if (t.uif_only || t.uif_load) && t.uif_address == 0 {
        j.broken = true;
        return false;
    }
    // SAFETY: as above.
    unsafe {
        (*bcl).used = 16;
        (*ind).used = 256;
    }
    jobs().push(SeenJob { target: t, clear: None, tmu: Vec::new() });
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job and a draw whose pointers live for the call.
    let (j, d) = unsafe { (&mut *j, &*d) };
    let tmu = if d.tmu.is_null() || d.num_tmu == 0 {
        Vec::new()
    } else {
        // SAFETY: `num_tmu` records, live for the call.
        unsafe { std::slice::from_raw_parts(d.tmu, d.num_tmu as usize) }.to_vec()
    };
    j.draws += 1;
    // SAFETY: the job's BCL is live.
    unsafe { (*j.bcl).used += 120 };
    if let Some(job) = jobs().last_mut() {
        job.tmu.push(tmu);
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
        /* the tile list is written from the job's target as it is now
         * (v3d_job.c emit_tile_list reads j->t): the back end drops the
         * render image from an open job whose image it frees */
        job.target = j.t;
    }
    true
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
unsafe extern "C" fn v3d_frame_alloc_sizes(t: *const V3dTiling, _draws: u32, _page: u32, ta: *mut u32, ts: *mut u32) {
    // SAFETY: the backend's parameters.
    unsafe {
        let n = (*t).tiles_x * (*t).tiles_y;
        *ta = n * 128 + 8192;
        *ts = n * 256;
    }
}

/* ---- the platform ------------------------------------------------------------ */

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

/// The CPU view of `n` bytes at GPU address `gpu`.
fn platform_cpu(p: &mut Platform, gpu: u64, n: usize) -> *mut u8 {
    let (base, a) = p.allocs.range_mut(..=gpu).next_back().expect("an allocation below the address");
    let off = (gpu - base) as usize;
    assert!(off + n <= a.size, "0x{gpu:x}+{n} is past its allocation");
    // SAFETY: inside the allocation.
    unsafe { (a.mem.as_mut_ptr() as *mut u8).add(off) }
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

/// The "GPU": every job completes inside its submit (as src/osal/linux.c),
/// and a job into the target the test renders into stores its picture.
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
    sample_textures(&job);
    store_target(&job);
    fence as i64
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.kicks.len() as i64)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    // SAFETY: the backend's query arguments, passed on.
    if let Some(rc) = unsafe { tfu_query(what, out, out_sz) } {
        return rc;
    }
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
    -22 /* the default budgets, no clock */
}

/// The library logs every line as `log("%s", line)` (`osal::log_str`), so a
/// two-pointer function takes it; on x86-64 and AArch64 Linux a variadic call
/// passes those two arguments as a plain one does.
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

/* ---- the TFU, as src/osal/linux.c models it ------------------------------------ */

/// The layout of a `w` x `h` render image of `levels` levels, as
/// `texture::rt_layout` lays it out: level 0 without the UIF XOR.
fn rt_layout(w: u32, h: u32, levels: u32) -> Option<V3dTexLayout> {
    let mut l = V3dTexLayout::default();
    // SAFETY: a live layout to fill.
    if !unsafe { v3d_tex_layout(w, h, levels, 4, &mut l) } {
        return None;
    }
    if l.slices[0].tiling == V3D_TEX_TILING_UIF_XOR {
        l.slices[0].tiling = V3D_TEX_TILING_UIF_NO_XOR;
    }
    Some(l)
}

/// One TFU mipmap job, as linux.c's `tfu_run` runs it: the job words are
/// checked against the packer's own for the layout they name, then levels
/// 1.. of the image are made from its level 0 with the 8-bit box filter.
fn tfu_run(q: &OsalV3dTfu) -> i32 {
    let (w, h) = (q.ios & 0xffff, q.ios >> 16);
    let levels = ((q.icfg >> 5) & 0xf) + 1;
    let level0 = q.ioa & !0x3f;
    let Some(l) = rt_layout(w, h, levels) else { return -22 };
    let Some(base) = level0.checked_sub(l.slices[0].offset) else { return -22 };
    let mut j = V3dTexTfuJob::default();
    // SAFETY: a live layout and job.
    if levels < 2 || !unsafe { v3d_tex_tfu_pack_mipmap(&l, V3D_TFU_TTYPE_RGBA8, base, &mut j) } {
        return -22;
    }
    let words = [j.icfg, j.iia, j.iis, j.ica, j.iua, j.ioa, j.ios, j.coef0];
    if words != [q.icfg, q.iia, q.iis, q.ica, q.iua, q.ioa, q.ios, q.coef0] {
        return -22;
    }
    with_platform(|p| {
        let image = platform_cpu(p, u64::from(base), l.size as usize);
        let mut rows = vec![0u8; (w * h * 4) as usize];
        // SAFETY: the image's live mapping holds the laid-out chain; `rows` is level 0's size.
        assert!(unsafe { v3d_tex_load_box(image, &l, 0, 0, 0, w, h, rows.as_mut_ptr(), w * 4) });
        let (mut lw, mut lh) = (w, h);
        for level in 1..levels {
            rows = common::box_level(&rows, lw, lh);
            (lw, lh) = ((lw / 2).max(1), (lh / 2).max(1));
            // SAFETY: as above; `rows` is the level's rows.
            unsafe { v3d_tex_store_level(image, &l, level, rows.as_ptr(), lw * 4) };
        }
    });
    0
}

/// The TFU's answers to the back end's queries: a mipmap job is run within
/// its query (`OSAL_QUERY_V3D_TFU_QUEUE`, fence 0: every render has completed
/// in its submit); the least size is above every texture here, so the copies
/// are tiled by the CPU. `None` for any other query.
unsafe fn tfu_query(what: u32, out: *mut c_void, out_sz: usize) -> Option<i32> {
    use yakogl::osal::{OSAL_QUERY_V3D_TFU_MIN_BYTES, OSAL_QUERY_V3D_TFU_QUEUE};
    match what {
        OSAL_QUERY_V3D_TFU_MIN_BYTES if out_sz == 4 => {
            // SAFETY: a u32 out-parameter.
            unsafe { *(out as *mut u32) = 1 << 20 };
            Some(0)
        }
        OSAL_QUERY_V3D_TFU_QUEUE if out_sz == size_of::<OsalV3dTfuQueue>() => {
            // SAFETY: the backend's in/out struct of that size.
            let q = unsafe { &mut *(out as *mut OsalV3dTfuQueue) };
            q.fence = 0;
            q.tfu.rc = tfu_run(&q.tfu);
            Some(0)
        }
        _ => None,
    }
}

/// The render pass of a job on the target the test is rendering into
/// (`TARGET`), as the stand-in GPU runs it, following the job's tile
/// list (v3d_job.c `emit_tile_list`): the tile buffer starts from what
/// the job loads (`load_rt0`: the raster storage, or the render image
/// with `uif_load`) or from its clear colour; the picture of frame
/// `PHASE` is drawn over it;
/// then it is stored into the raster storage unless the job stores the
/// image alone (`uif_only`), and into the render image (`uif_address`) in
/// its layout. A CPU reader that finds the storage stale fails a test.
fn store_target(job: &SeenJob) {
    let t = &job.target;
    let (w, h) = (t.width, t.height);
    if t.address == 0 || TARGET.load(Ordering::SeqCst) != (u64::from(w) << 32 | u64::from(h)) {
        return;
    }
    let clear = job.clear.expect("the job was ended");
    let picture = common::level0(PHASE.load(Ordering::SeqCst), w, h);
    with_platform(|p| {
        /* the image's layout: the one whose allocation (the layout's size
         * and a page) starts a page before level 0's base */
        let image = (t.uif_address != 0).then(|| {
            let found = (1..=16).find_map(|levels| {
                let l = rt_layout(w, h, levels)?;
                let base = t.uif_address.checked_sub(l.slices[0].offset)?;
                let (start, a) = p.allocs.range(..=u64::from(base)).next_back()?;
                (start.next_multiple_of(4096) == u64::from(base) && a.size == l.size as usize + 4096)
                    .then_some((l, base))
            });
            let (l, base) = found.expect("the render image is an allocation of a layout the job's address names");
            assert_eq!(t.uif_memory_format, l.slices[0].tiling, "the image's memory format is the layout's tiling");
            (l, base)
        });
        assert!(!t.uif_load || image.is_some(), "a job loads an image it names");
        let raster = platform_cpu(p, u64::from(t.address), (t.stride * h) as usize);
        /* the tile buffer, rows of `w` texels */
        let mut tb = vec![0u8; (w * h * 4) as usize];
        if !clear.load_rt0 {
            tb = clear.rgba8.to_le_bytes().repeat((w * h) as usize);
        } else if let Some((l, base)) = image.filter(|_| t.uif_load) {
            let img = platform_cpu(p, u64::from(base), l.size as usize);
            // SAFETY: the image's live mapping holds the laid-out chain; `tb` is level 0's size.
            assert!(unsafe { v3d_tex_load_box(img, &l, 0, 0, 0, w, h, tb.as_mut_ptr(), w * 4) });
        } else {
            for y in 0..h as usize {
                // SAFETY: row `y` of the raster target, `w` texels inside `stride * h` bytes.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        raster.add(y * t.stride as usize),
                        tb.as_mut_ptr().add(y * w as usize * 4),
                        w as usize * 4,
                    )
                };
            }
        }
        tb.copy_from_slice(&picture);
        if !t.uif_only {
            for y in 0..h as usize {
                // SAFETY: as the load above.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        tb.as_ptr().add(y * w as usize * 4),
                        raster.add(y * t.stride as usize),
                        w as usize * 4,
                    )
                };
            }
        }
        if let Some((l, base)) = image {
            let img = platform_cpu(p, u64::from(base), l.size as usize);
            // SAFETY: the image's live mapping holds the laid-out chain; `tb` is level 0.
            assert!(unsafe { v3d_tex_store_box(img, &l, 0, 0, 0, w, h, tb.as_ptr(), w * 4) });
        }
    });
}

/* ---- the context ------------------------------------------------------------- */

const CANVAS: (i32, i32) = (40, 30);

static LOCK: Mutex<()> = Mutex::new(());
static TARGET: AtomicU64 = AtomicU64::new(0);
static PHASE: AtomicU32 = AtomicU32::new(0);
/// The texels of the texture the last submitted job that samples one read,
/// level 0 in rows of `W` texels.
static SAMPLED: Mutex<Vec<u8>> = Mutex::new(Vec::new());

fn sampled() -> Vec<u8> {
    SAMPLED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What the TMU reads in `job`: level 0 of the image its last draw's texture
/// state names, untiled, when it is a `W` x `H` one.
fn sample_textures(job: &SeenJob) {
    let Some(tmu) = job.tmu.last().and_then(|d| d.first()) else { return };
    with_platform(|p| {
        let rec = platform_cpu(p, u64::from(tmu.tex_state & !0xf), 16) as usize;
        let states = STATES.lock().unwrap_or_else(|e| e.into_inner());
        let st = states.iter().rev().find(|(at, _)| *at == rec).expect("a packed texture state").1;
        if (st.width, st.height) != (W, H) {
            return;
        }
        let l = rt_layout(W, H, 1).expect("the layout of one level");
        let image = platform_cpu(p, u64::from(st.base), l.size as usize);
        let mut rows = vec![0u8; (W * H * 4) as usize];
        // SAFETY: the image's live mapping holds the level; `rows` is its size.
        assert!(unsafe { v3d_tex_load_box(image, &l, 0, 0, 0, W, H, rows.as_mut_ptr(), W * 4) });
        *SAMPLED.lock().unwrap_or_else(|e| e.into_inner()) = rows;
    });
}

/// The EGL objects of a test; torn down when dropped.
struct Rig {
    dpy: EGLDisplay,
    surface: EGLSurface,
    ctx: EGLContext,
    _g: MutexGuard<'static, ()>,
}

/// The back end on the stand-in platform and a current ES 3 context on a
/// pbuffer.
fn rig() -> Rig {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    /* a fresh back end counts kicks from 1; memory the previous one left
     * allocated stays (the GL core may still point at it) */
    with_platform(|p| {
        p.kicks.clear();
        p.log.clear();
    });
    jobs().clear();
    // SAFETY: statics, under the lock; EGL calls with live handles and
    // EGL_NONE-terminated lists.
    unsafe {
        osal_set_ops(osal());
        yakogl::backend::g_backend = &yakogl_backend_v3d;
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "{:?}", logs());
        let list = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_NONE];
        let (mut cfg, mut n): (EGLConfig, _) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, list.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a pbuffer config");
        let size = [EGL_WIDTH, CANVAS.0, EGL_HEIGHT, CANVAS.1, EGL_NONE];
        let surface = eglCreatePbufferSurface(dpy, cfg, size.as_ptr());
        let version = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), version.as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surface, surface, ctx), 1, "{:?}", logs());
        Rig { dpy, surface, ctx, _g: g }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let none = core::ptr::null_mut();
        // SAFETY: the handles `rig` made, under the lock.
        unsafe {
            eglMakeCurrent(self.dpy, none, none, none);
            eglDestroyContext(self.dpy, self.ctx);
            eglDestroySurface(self.dpy, self.surface);
            eglTerminate(self.dpy);
        }
        yakogl::backend::shutdown();
    }
}

impl Rig {
    /// A texture on an EGLImage of `tex` (eglCreateImageKHR, then
    /// glEGLImageTargetTexture2DOES).
    fn image_of(&self, tex: GLuint) -> EGLImage {
        // SAFETY: live handles; a texture's client buffer is its name.
        let image = unsafe {
            eglCreateImageKHR(
                self.dpy,
                self.ctx,
                EGL_GL_TEXTURE_2D as EGLenum,
                tex as usize as EGLClientBuffer,
                core::ptr::null(),
            )
        };
        assert!(!image.is_null(), "eglCreateImageKHR: {:?}", logs());
        image
    }
}

/// A texture on the storage `image` shares.
fn sibling_of(image: EGLImage) -> GLuint {
    let mut tex = 0;
    // SAFETY: plain GL calls; a live image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
        glEGLImageTargetTexture2DOES(GL_TEXTURE_2D, image);
        assert_eq!(glGetError(), GL_NO_ERROR, "glEGLImageTargetTexture2DOES: {:?}", logs());
    }
    tex
}

fn logs() -> Vec<String> {
    with_platform(|p| p.log.clone())
}

fn shader(type_: GLenum, src: &str) -> GLuint {
    let c = CString::new(src).unwrap();
    // SAFETY: plain GL calls; the string lives for the call.
    unsafe {
        let s = glCreateShader(type_);
        let srcs = [c.as_ptr()];
        glShaderSource(s, 1, srcs.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile 0x{type_:x}: {src}\n{:?}", logs());
        s
    }
}

fn program(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    let name = CString::new("a_position").unwrap();
    // SAFETY: plain GL calls on valid handles.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, name.as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link failed: {:?}", logs());
        p
    }
}

/// The render pass's program draws a constant (the stand-in GPU stores the
/// picture); the scene's samples unit 0.
const FILL_VS: &str = "attribute vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const FILL_FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
const SAMPLE_VS: &str = "attribute vec4 a_position;\nvarying vec2 v_coord;\n\
    void main() { v_coord = a_position.xy * 0.5 + 0.5; gl_Position = a_position; }\n";
const SAMPLE_FS: &str = "precision mediump float;\nuniform sampler2D Tex;\nvarying vec2 v_coord;\n\
    void main() { gl_FragColor = texture2D(Tex, v_coord); }\n";

/* a quad over the whole target at z = 0, (x, y, z) per vertex */
static QUAD: [f32; 18] = [
    -1.0, -1.0, 0.0, 1.0, -1.0, 0.0, -1.0, 1.0, 0.0, //
    -1.0, 1.0, 0.0, 1.0, -1.0, 0.0, 1.0, 1.0, 0.0,
];

fn draw_quad() {
    // SAFETY: plain GL calls; the array is a static.
    unsafe {
        glVertexAttribPointer(0, 3, GL_FLOAT, 0, 12, QUAD.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
}

/// What glmark2 terrain and refract make: an RGBA8 texture of `w` x `h`,
/// level 0 only (glTexImage2D with no data), sampled with a mipmap filter,
/// and the FBO with it as the colour attachment.
fn render_target(w: i32, h: i32) -> (GLuint, GLuint) {
    let (mut tex, mut fbo) = (0, 0);
    // SAFETY: room for one name each; a null image.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, h, 0, GL_RGBA, GL_UNSIGNED_BYTE, core::ptr::null());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    (tex, fbo)
}

/// The render images' counters since init: (chains the TFU made, samples
/// Level `l` of `tex` as the storage holds it: rows of `w >> l` texels, 4
/// bytes each, without the row padding.
fn level_rows(tex: GLuint, l: u32) -> Vec<u8> {
    let t = &context::current().expect("a current context").objs_ref().textures[tex as usize];
    let (lw, lh) = ((t.width >> l).max(1) as usize, (t.height >> l).max(1) as usize);
    let (pitch, off) = (t.level_pitch_at(l) as usize, t.level_off[l as usize] as usize);
    // SAFETY: the texture's live storage, `mem.size` bytes.
    let mem = unsafe { core::slice::from_raw_parts(t.mem.cpu as *const u8, t.mem.size) };
    (0..lh).flat_map(|y| mem[off + y * pitch * 4..off + (y * pitch + lw) * 4].iter().copied()).collect()
}

/* ---- the readers ---------------------------------------------------------------- */

/// glmark2 refract's shape at a size the host test can afford: POT, 64x32.
const W: u32 = 64;
const H: u32 = 32;

/// A rendered-into texture, its FBO and the two programs.
struct Scene {
    tex: GLuint,
    fbo: GLuint,
    fill: GLuint,
    sample: GLuint,
}

fn scene() -> Scene {
    let (fill, sample) = (program(FILL_VS, FILL_FS), program(SAMPLE_VS, SAMPLE_FS));
    let (tex, fbo) = render_target(W as i32, H as i32);
    /* sampled without a mipmap filter: level 0 alone is complete, so the
     * draws of `sample_it` sample the target (with the mipmap filter and
     * no chain it is incomplete, sampled as the stand-in texture, and no
     * render image is ever made) */
    // SAFETY: plain GL calls on a live name.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
    }
    TARGET.store(u64::from(W) << 32 | u64::from(H), Ordering::SeqCst);
    Scene { tex, fbo, fill, sample }
}

/// The render pass of frame `phase` into `fbo`: the job is left open, as
/// the scene's own draws leave it until something submits it.
fn render_into(s: &Scene, fbo: GLuint, phase: u32) {
    PHASE.store(phase, Ordering::SeqCst);
    // SAFETY: plain GL calls on live names.
    unsafe {
        glUseProgram(s.fill);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glViewport(0, 0, W as i32, H as i32);
    }
    draw_quad();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, CANVAS.0, CANVAS.1);
    }
}

fn render(s: &Scene, phase: u32) {
    render_into(s, s.fbo, phase);
}

/// The scene's draw of the window system's framebuffer that samples `tex`
/// (the GPU's reader of the target), then glFinish.
fn sample_it(s: &Scene, tex: GLuint) {
    let name = CString::new("Tex").unwrap();
    // SAFETY: plain GL calls on live names.
    unsafe {
        glUseProgram(s.sample);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
        glUniform1i(glGetUniformLocation(s.sample, name.as_ptr()), 0);
    }
    draw_quad();
    // SAFETY: plain GL call.
    unsafe { glFinish() };
}

fn fbo_of(tex: GLuint, level: i32) -> GLuint {
    let mut fbo = 0;
    // SAFETY: plain GL calls on live names.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, level);
        let st = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(st, GL_FRAMEBUFFER_COMPLETE, "level {level} as a colour attachment: {:?}", logs());
    }
    fbo
}

/// glReadPixels of the whole `w` x `h` colour attachment of `fbo`.
fn read_fbo(fbo: GLuint, w: u32, h: u32) -> Vec<u8> {
    let mut px = vec![0xa5u8; (w * h * 4) as usize];
    // SAFETY: plain GL calls; `px` is the size of the read.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glReadPixels(0, 0, w as i32, h as i32, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        let e = glGetError();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(e, GL_NO_ERROR, "glReadPixels: {:?}", logs());
    }
    px
}

/// The first texel where `got` and `want` (rows of `w` texels) differ.
fn assert_texels(got: &[u8], want: &[u8], w: u32, what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: the size");
    if let Some(i) = got.iter().zip(want).position(|(a, b)| a != b) {
        let t = i / 4;
        panic!(
            "{what}: texel ({}, {}) channel {} is {} where {} was rendered: {:?}",
            t as u32 % w,
            t as u32 / w,
            i % 4,
            got[i],
            want[i],
            logs()
        );
    }
}

/// The storage of `tex` is stale: frame `old` in it, frame `new` in the
/// render image alone.
fn make_stale(s: &Scene, old: u32, new: u32) {
    render(s, old);
    sample_it(s, s.tex);
    render(s, new);
    sample_it(s, s.tex);
    assert_texels(&level_rows(s.tex, 0), &common::level0(old, W, H), W, "the storage is stale before the image");
    assert_texels(&sampled(), &common::level0(new, W, H), W, "the draw samples the render image");
}

#[test]
fn an_image_of_a_stale_target_shares_the_newest_render() {
    let r = rig();
    let s = scene();
    make_stale(&s, 1, 2);
    let image = r.image_of(s.tex);
    let want = common::level0(2, W, H);
    assert_texels(&level_rows(s.tex, 0), &want, W, "the shared storage once the image exists");
    let sib = sibling_of(image);
    sample_it(&s, sib);
    assert_texels(&sampled(), &want, W, "sampled through the image");
    assert_texels(&read_fbo(fbo_of(sib, 0), W, H), &want, W, "read through the image");
}

#[test]
fn an_image_made_while_the_render_is_open_shares_it() {
    let r = rig();
    let s = scene();
    make_stale(&s, 1, 2);
    render(&s, 3);
    r.image_of(s.tex);
    assert_texels(&level_rows(s.tex, 0), &common::level0(3, W, H), W, "the open job's render is in the storage");
}

/// The target has a render image slot but nothing stale in it when the
/// EGLImage is made: its later renders go to the storage all the same.
#[test]
fn a_render_after_the_image_reaches_the_shared_storage() {
    for stale in [false, true] {
        let r = rig();
        let s = scene();
        if stale {
            make_stale(&s, 1, 2);
        } else {
            render(&s, 1);
            sample_it(&s, s.tex);
        }
        let sib = sibling_of(r.image_of(s.tex));
        for phase in 3..=5 {
            render(&s, phase);
            // SAFETY: plain GL call.
            unsafe { glFinish() };
            let want = common::level0(phase, W, H);
            let what = format!("stale {stale}, frame {phase}");
            assert_texels(&level_rows(s.tex, 0), &want, W, &format!("{what}: the storage, no reader asked"));
            sample_it(&s, sib);
            assert_texels(&sampled(), &want, W, &format!("{what}: sampled through the image"));
            sample_it(&s, s.tex);
            assert_texels(&sampled(), &want, W, &format!("{what}: sampled through the source"));
        }
    }
}

#[test]
fn a_write_through_the_image_is_what_the_source_samples() {
    let r = rig();
    let s = scene();
    make_stale(&s, 1, 2);
    let sib = sibling_of(r.image_of(s.tex));
    sample_it(&s, s.tex);
    /* an upload */
    let upload = common::level0(6, W, H);
    // SAFETY: plain GL calls; `upload` is the whole level.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, sib);
        let (w, h) = (W as i32, H as i32);
        glTexSubImage2D(GL_TEXTURE_2D, 0, 0, 0, w, h, GL_RGBA, GL_UNSIGNED_BYTE, upload.as_ptr() as *const c_void);
        assert_eq!(glGetError(), GL_NO_ERROR, "glTexSubImage2D: {:?}", logs());
    }
    sample_it(&s, s.tex);
    assert_texels(&sampled(), &upload, W, "an upload through the image");
    /* a render */
    render_into(&s, fbo_of(sib, 0), 7);
    sample_it(&s, s.tex);
    assert_texels(&sampled(), &common::level0(7, W, H), W, "a render through the image");
    assert_texels(&read_fbo(s.fbo, W, H), &common::level0(7, W, H), W, "read through the source");
}

/// glGenerateMipmap left levels 1.. in the render image: they are in the
/// storage once the image exists, and the source keeps them.
#[test]
fn a_chain_the_tfu_made_is_written_back_for_the_image() {
    let r = rig();
    let s = scene();
    /* the first sample registers the target, the second call lays its image
     * out with the chain's levels, and the third finds it rendered */
    for phase in 1..=3 {
        render(&s, phase);
        // SAFETY: plain GL calls on a live name.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, s.tex);
            glGenerateMipmap(GL_TEXTURE_2D);
            assert_eq!(glGetError(), GL_NO_ERROR, "glGenerateMipmap: {:?}", logs());
        }
        sample_it(&s, s.tex);
    }
    let level0 = common::level0(3, W, H);
    let level1 = common::box_level(&level0, W, H);
    assert_ne!(level_rows(s.tex, 1), level1, "the chain is in the render image alone");
    r.image_of(s.tex);
    assert_texels(&level_rows(s.tex, 0), &level0, W, "level 0");
    assert_texels(&level_rows(s.tex, 1), &level1, W / 2, "level 1");
    assert_texels(&level_rows(s.tex, 2), &common::box_level(&level1, W / 2, H / 2), W / 4, "level 2");
}
