// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A partial texture update on V3D 4.2 tiles its box alone into the kept
//! tiled copy (src/v3d/backend.rs `patch_copy`; issue #34069). It used to
//! tile nothing at the upload and every sampled level again at the next draw.
//!
//! GL calls run through the GL core against the REAL V3D 4.2 backend and the
//! REAL tiling code (`driver/src/v3d/v3d_tex.c`, built with `cc` and loaded
//! with `dlopen`; the rig is tests/v3d_copy_reasons.rs's). The job builder is
//! stood in for by fakes. The platform's "GPU" reads each textured draw's
//! image when the draw's job finishes, not when it is recorded, then stores
//! the job's clear colours into its render targets (draws store nothing) and
//! runs the TFU jobs queued behind it; and memory
//! freed under a job is overwritten once that job has finished, so an update
//! that reached a copy too early, or a copy freed too early, shows in what an
//! earlier draw sampled.
//!
//! Every case checks the texels each draw sampled, read back out of the tiled
//! image, and the number of texels tiled: the box's, and none at the draw.
//!
//! Run: `cargo test --no-default-features --features
//! host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_tex_patch`.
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
/* the fakes and trampolines take the C functions' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once, OnceLock};

use yakogl::gl::consts::*;
use yakogl::gl::context::{self, GlContext};
use yakogl::gl::draw::glDrawArrays;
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
use yakogl::v3d::texture::rt_layout;

/* ---- the real layout code, built from driver/src/v3d/v3d_tex.c ------------- */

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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_tex_patch");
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

/* The signatures are src/v3d/ffi.rs's, kept as written (see
 * tests/depth_resolve_v3d.rs: rustfmt releases wrap these differently). */
#[rustfmt::skip]
mod trampolines {
    use super::*;

    trampoline!(v3d_tex_layout(width: u32, height: u32, levels: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_layout_msaa(width: u32, height: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_tfu_pack(l: *const V3dTexLayout, ttype: u32, src: u32, stride: u32, dst: u32,
                                 j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_tfu_pack_mipmap(l: *const V3dTexLayout, ttype: u32, image: u32, j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_layer_stride(l: *const V3dTexLayout) -> u32);
    trampoline!(v3d_tex_layers_size(l: *const V3dTexLayout, layers: u32, out: *mut u32) -> bool);
    trampoline!(v3d_tex_load_box(image: *const u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                 dst: *mut u8, stride: u32) -> bool);
    trampoline!(v3d_tex_state_from_layout(s: *mut V3dTexState, l: *const V3dTexLayout));
    trampoline!(v3d_tex_pack_sampler(out: *mut u8, s: *const V3dSampler) -> bool);
    trampoline!(v3d_tex_pack_sampler_compare(out: *mut u8, s: *const V3dSampler, compare_op: u32) -> bool);
}

/// Texels the backend had tiled since the process started: every store goes
/// through one of the two functions below.
static TILED_TEXELS: AtomicU64 = AtomicU64::new(0);

fn tiled_texels() -> u64 {
    TILED_TEXELS.load(Ordering::Relaxed)
}

#[no_mangle]
unsafe extern "C" fn v3d_tex_store_level(
    image: *mut u8,
    l: *const V3dTexLayout,
    level: u32,
    src: *const u8,
    stride: u32,
) {
    // SAFETY: the backend's live layout.
    let (w, h) = unsafe { ((*l).width, (*l).height) };
    TILED_TEXELS.fetch_add(u64::from((w >> level).max(1)) * u64::from((h >> level).max(1)), Ordering::Relaxed);
    // SAFETY: the C function's own signature (src/v3d/ffi.rs).
    let f: unsafe extern "C" fn(*mut u8, *const V3dTexLayout, u32, *const u8, u32) =
        unsafe { std::mem::transmute(sym("v3d_tex_store_level")) };
    // SAFETY: the library's call, passed on.
    unsafe { f(image, l, level, src, stride) }
}

type StoreBox = unsafe extern "C" fn(*mut u8, *const V3dTexLayout, u32, u32, u32, u32, u32, *const u8, u32) -> bool;

#[no_mangle]
unsafe extern "C" fn v3d_tex_store_box(
    image: *mut u8,
    l: *const V3dTexLayout,
    level: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    src: *const u8,
    stride: u32,
) -> bool {
    TILED_TEXELS.fetch_add(u64::from(w) * u64::from(h), Ordering::Relaxed);
    // SAFETY: the C function's own signature (src/v3d/ffi.rs).
    let f: StoreBox = unsafe { std::mem::transmute(sym("v3d_tex_store_box")) };
    // SAFETY: the library's call, passed on.
    unsafe { f(image, l, level, x, y, w, h, src, stride) }
}

#[no_mangle]
unsafe extern "C" fn v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool {
    // SAFETY: the C function's signature.
    let f: unsafe extern "C" fn(*mut u8, *const V3dTexState) -> bool =
        unsafe { std::mem::transmute(sym("v3d_tex_pack_state")) };
    // SAFETY: the backend's live state.
    let base = unsafe { (*s).base };
    with_platform(|p| {
        let gpu = p.gpu_of(out as usize);
        p.records.insert(gpu, base)
    });
    // SAFETY: the library's call, passed on; `s` is its live state.
    unsafe { f(out, s) }
}

/* ---- the job builder, stood in for (driver/src/v3d/v3d_job.c) -------------- */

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
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job and a draw whose pointers live for the call.
    let (j, d) = unsafe { (&mut *j, &*d) };
    j.draws += 1;
    if d.num_tmu != 0 {
        // SAFETY: num_tmu live bindings.
        let rec = unsafe { (*d.tmu).tex_state };
        with_platform(|p| {
            let base = p.records[&rec];
            p.open_draws.push(base);
        });
    }
    // SAFETY: the job's BCL is live.
    unsafe { (*j.bcl).used += 120 };
    V3D_JOB_OK
}

#[no_mangle]
unsafe extern "C" fn v3d_job_end(
    j: *mut V3dJob,
    c: *const V3dJobClear,
    _tile_list_start: *mut u32,
    _tile_list_end: *mut u32,
) -> bool {
    // SAFETY: the backend passes its live job; its lists are live.
    unsafe {
        (*(*j).bcl).used += 1;
        (*(*j).rcl).used = 200;
    }
    // SAFETY: as above, and its live clear values.
    let (t, c) = unsafe { ((*j).t, &*c) };
    with_platform(|p| {
        p.open_stores.clear();
        if !c.load_rt0 && t.address != 0 {
            if !t.uif_only {
                p.open_stores.push((t.address, t.stride * t.height, c.rgba8));
            }
            if t.uif_address != 0 {
                /* level 0 is the last of the image, the allocation's slack
                 * after it */
                p.open_stores.push((t.uif_address, u32::MAX, c.rgba8));
            }
        }
        for n in 0..(t.rts.max(1) - 1) as usize {
            if !c.load_rt[n] && t.rt[n].address != 0 {
                p.open_stores.push((t.rt[n].address, t.rt[n].stride * t.height, c.rgba8_rt[n]));
            }
        }
    });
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

/// What the platform saw, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ev {
    /// A job submitted: its fence.
    Submit(usize),
    /// A wait() on a fence: the CPU waiting for the GPU.
    Wait(i64),
}

const GPU_BASE: u64 = 0x0100_0000;

/// An allocation's bytes, and the place in them a texture record names: the
/// image's level 0, which its smaller levels come before.
type Memory = (usize, Vec<u8>);

/// An allocation: leaked, so that a late read finds what the test left there.
struct Alloc {
    cpu: usize,
    size: usize,
}

#[derive(Default)]
struct Platform {
    next: u64,
    allocs: BTreeMap<u64, Alloc>,
    /// Allocations the backend freed while a job was recorded or in flight,
    /// held until no job is (v3d_frees.h), then overwritten.
    held: Vec<u64>,
    /// Texture state records packed: their GPU address, and the image each
    /// points at.
    records: BTreeMap<u32, u32>,
    /// The image each textured draw of the job being recorded samples, and
    /// of the job in flight.
    open_draws: Vec<u32>,
    flight_draws: Vec<u32>,
    /// The colour stores of the same two jobs: address, bytes (at most to the
    /// allocation's end), texel.
    open_stores: Vec<(u32, u32, u32)>,
    flight_stores: Vec<(u32, u32, u32)>,
    /// TFU jobs that run once the job in flight has.
    tfu_queued: Vec<OsalV3dTfu>,
    /// Mip chains the TFU made.
    chains: usize,
    /// What the "GPU" sampled: for every textured draw, when its job
    /// finished, the address its record names and the memory there at that
    /// moment.
    sampled: Vec<(u32, Memory)>,
    /// gpu_alloc has no memory.
    full: bool,
    kicks: usize,
    /// The highest completed fence and the job in flight (one at most).
    completed: usize,
    inflight: Option<usize>,
    events: Vec<Ev>,
    log: Vec<String>,
}

impl Platform {
    /// The GPU address of CPU address `cpu`.
    fn gpu_of(&self, cpu: usize) -> u32 {
        let (base, a) = self.allocs.iter().find(|(_, a)| (a.cpu..a.cpu + a.size).contains(&cpu)).expect("GPU memory");
        (base + (cpu - a.cpu) as u64) as u32
    }

    /// The allocation that holds `gpu`: its bytes, and where `gpu` is in them.
    fn bytes_at(&self, gpu: u32) -> Memory {
        let (base, a) = self.allocs.range(..=u64::from(gpu)).next_back().expect("GPU memory");
        let off = (u64::from(gpu) - base) as usize;
        assert!(off < a.size, "an address outside every allocation");
        // SAFETY: the allocation, which is never given back.
        (off, unsafe { core::slice::from_raw_parts(a.cpu as *const u8, a.size) }.to_vec())
    }

    /// `gpu .. gpu + bytes`, or to the allocation's end.
    fn at(&mut self, gpu: u32, bytes: u32) -> &mut [u8] {
        let (base, a) = self.allocs.range(..=u64::from(gpu)).next_back().expect("GPU memory");
        let off = (u64::from(gpu) - base) as usize;
        assert!(off < a.size, "an address outside every allocation");
        // SAFETY: inside the allocation, which is never given back; the
        // platform's lock is held and the backend is not running.
        unsafe { core::slice::from_raw_parts_mut((a.cpu + off) as *mut u8, (a.size - off).min(bytes as usize)) }
    }

    /// Run a TFU job that makes levels 1.. of a render image from its level 0,
    /// which is of one colour here, so every level is.
    fn tfu(&mut self, q: &OsalV3dTfu) {
        let (w, h, levels) = (q.ios & 0xffff, q.ios >> 16, ((q.icfg >> 5) & 0xf) + 1);
        let l = rt_layout(w, h, levels).expect("a layout");
        let image = self.at((q.ioa & !0x3f) - l.slices[0].offset, l.size);
        let mut rows = vec![0u8; (w * h * 4) as usize];
        // SAFETY: `image` holds the layout's bytes, `rows` level 0's.
        assert!(unsafe { v3d_tex_load_box(image.as_ptr(), &l, 0, 0, 0, w, h, rows.as_mut_ptr(), w * 4) });
        assert!(rows.chunks(4).all(|p| p == &rows[..4]), "level 0 is of one colour");
        for level in 1..levels {
            let (lw, lh) = ((w >> level).max(1), (h >> level).max(1));
            // SAFETY: the C function's own signature; not the counted
            // trampoline, which is the backend's.
            let f: StoreBox = unsafe { std::mem::transmute(sym("v3d_tex_store_box")) };
            // SAFETY: as above; a level is no larger than level 0.
            assert!(unsafe { f(image.as_mut_ptr(), &l, level, 0, 0, lw, lh, rows.as_ptr(), lw * 4) });
        }
        self.chains += 1;
    }

    /// Overwrite the held frees once no job can read them.
    fn drain(&mut self) {
        if self.inflight.is_some() || !self.open_draws.is_empty() {
            return;
        }
        for gpu in core::mem::take(&mut self.held) {
            let a = &self.allocs[&gpu];
            // SAFETY: the whole allocation, which the backend gave up.
            unsafe { core::ptr::write_bytes(a.cpu as *mut u8, 0xdd, a.size) };
        }
    }
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

/// Finish the job in flight: its draws sample their images now, as late as a
/// GPU may, its targets are stored, the TFU jobs behind it run, and the frees that waited for it go back.
fn finish(p: &mut Platform) {
    if let Some(f) = p.inflight.take() {
        for image in core::mem::take(&mut p.flight_draws) {
            let bytes = p.bytes_at(image);
            p.sampled.push((image, bytes));
        }
        for (gpu, bytes, texel) in core::mem::take(&mut p.flight_stores) {
            p.at(gpu, bytes).as_chunks_mut().0.fill(texel.to_le_bytes());
        }
        for q in core::mem::take(&mut p.tfu_queued) {
            p.tfu(&q);
        }
        p.completed = f;
        p.drain();
    }
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        if p.full || size == 0 || size > 256 << 20 {
            return -12;
        }
        /* u64 backing: every u32 view of it is aligned */
        let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
        let gpu = GPU_BASE + p.next;
        p.next += (size as u64).div_ceil(4096) * 4096;
        // SAFETY: the caller passes a writable descriptor.
        unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
        p.allocs.insert(gpu, Alloc { cpu: cpu as usize, size });
        0
    })
}

unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller passes its descriptor.
    let m = unsafe { *mem };
    if !m.impl_.is_null() {
        with_platform(|p| {
            p.held.push(m.gpu);
            p.drain();
        });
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

/// One job in flight: the one before is finished first (zephyr_v3d.c
/// z_submit), and this one runs until a wait() or the next submit.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<V3dKick>() {
        return -22;
    }
    let _ = kick;
    with_platform(|p| {
        finish(p);
        p.kicks += 1;
        let fence = p.kicks;
        p.inflight = Some(fence);
        p.flight_draws = core::mem::take(&mut p.open_draws);
        p.flight_stores = core::mem::take(&mut p.open_stores);
        p.events.push(Ev::Submit(fence));
        fence as i64
    })
}

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.events.push(Ev::Wait(fence));
        if p.inflight.is_some_and(|f| fence >= f as i64) {
            finish(p);
        }
        0
    })
}

/// The GPU never finishes on its own: only what a wait or a submit finished.
unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.completed as i64)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{
        OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_TFU_MIN_BYTES,
        OSAL_QUERY_V3D_TFU_QUEUE, OSAL_QUERY_V3D_VPM_BYTES,
    };
    if what == OSAL_QUERY_V3D_TFU_MIN_BYTES && out_sz == 4 {
        /* mip chains only: no copy is large enough for the TFU to tile */
        // SAFETY: a u32 out-parameter.
        unsafe { *(out as *mut u32) = 1 << 30 };
        return 0;
    }
    if what == OSAL_QUERY_V3D_TFU_QUEUE && out_sz == size_of::<OsalV3dTfuQueue>() {
        // SAFETY: the backend's in/out struct of that size.
        let q = unsafe { &mut *(out as *mut OsalV3dTfuQueue) };
        with_platform(|p| {
            q.tfu.rc = 0;
            q.fence = p.inflight.map_or(0, |f| f as i64);
            match p.inflight {
                Some(_) => p.tfu_queued.push(q.tfu),
                None => p.tfu(&q.tfu),
            }
        });
        return 0;
    }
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
                q.cpu = unsafe { (a.cpu as *mut u8).add((q.gpu - base) as usize) } as *mut c_void;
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
/// two-pointer function takes it (see tests/depth_resolve_v3d.rs).
unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: the library passes a NUL-terminated line.
    let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
    with_platform(|p| p.log.push(s));
}

type LogFn = unsafe extern "C" fn(*const c_char, ...);

unsafe extern "C" fn p_init(_platform_arg: *mut c_void) -> i32 {
    0
}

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

const CANVAS: (i32, i32) = (32, 32);

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();
static mut CTX: *mut GlContext = core::ptr::null_mut();

/// The one context and backend of the file, set up once; the tests take
/// turns, each starting with every job finished.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
            CTX = context::gl_context_create(CANVAS.0 as u32, CANVAS.1 as u32);
            assert!(!CTX.is_null(), "{:?}", logs());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with_platform(|p| p.sampled.clear());
    g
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

const SAMPLE_VS: &str = "attribute vec4 a_position;\nvarying vec2 v_coord;\n\
    void main() { v_coord = a_position.xy * 0.5 + 0.5; gl_Position = a_position; }\n";
const SAMPLE_FS: &str = "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_coord;\n\
    void main() { gl_FragColor = texture2D(u_tex, v_coord); }\n";

/* a quad over the whole target, (x, y, z) per vertex */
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

/* ---- a texture and what it should hold ------------------------------------------ */

/// A texture, the texels its storage should hold (level by level, tightly
/// packed, `cpp` bytes each) and how its pixels are uploaded.
struct Tex {
    name: GLuint,
    w: u32,
    h: u32,
    cpp: u32,
    format: GLenum,
    /// The levels a draw samples.
    levels: u32,
    want: Vec<Vec<u8>>,
    /// The next upload's texels differ from every earlier one's.
    seed: u32,
}

/// The stored bytes of one uploaded texel.
fn stored(format: GLenum, px: &[u8]) -> Vec<u8> {
    match format {
        GL_RGB => vec![px[0], px[1], px[2], 255],
        _ => px.to_vec(),
    }
}

/// The bytes of one uploaded texel.
fn upload_bytes(format: GLenum) -> usize {
    match format {
        GL_RGBA => 4,
        GL_RGB => 3,
        GL_LUMINANCE_ALPHA => 2,
        GL_LUMINANCE => 1,
        _ => panic!("0x{format:x}"),
    }
}

impl Tex {
    /// `levels` levels of a `w` x `h` texture (one, or the full chain), each uploaded whole, with a
    /// mipmap filter when there is more than one.
    fn new(format: GLenum, cpp: u32, w: u32, h: u32, levels: u32) -> Tex {
        let mut name = 0;
        let filter = if levels > 1 { GL_LINEAR_MIPMAP_LINEAR } else { GL_LINEAR };
        // SAFETY: plain GL calls with a live out pointer.
        unsafe {
            glGenTextures(1, &mut name);
            glBindTexture(GL_TEXTURE_2D, name);
            glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, filter as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        }
        let mut t = Tex { name, w, h, cpp, format, levels, want: Vec::new(), seed: 1 };
        for l in 0..levels {
            t.image(l);
        }
        t
    }

    fn size(&self, level: u32) -> (u32, u32) {
        ((self.w >> level).max(1), (self.h >> level).max(1))
    }

    /// The texels of all sampled levels: what tiling the whole texture costs.
    fn all(&self) -> u64 {
        (0..self.levels).map(|l| self.size(l)).map(|(w, h)| u64::from(w) * u64::from(h)).sum()
    }

    /// `n` texels no earlier upload had.
    fn pixels(&mut self, n: u32) -> Vec<u8> {
        self.seed += 1;
        let mut x = self.seed.wrapping_mul(0x9e37_79b9) | 1;
        (0..n as usize * upload_bytes(self.format))
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                (x >> 11) as u8
            })
            .collect()
    }

    /// glTexImage2D of a whole level.
    fn image(&mut self, level: u32) {
        let (w, h) = self.size(level);
        let px = self.pixels(w * h);
        // SAFETY: plain GL calls; `px` holds the level.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, self.name);
            glTexImage2D(
                GL_TEXTURE_2D,
                level as GLint,
                self.format as GLint,
                w as GLsizei,
                h as GLsizei,
                0,
                self.format,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        let texels = px.chunks(upload_bytes(self.format)).flat_map(|p| stored(self.format, p)).collect();
        if (level as usize) < self.want.len() {
            self.want[level as usize] = texels;
        } else {
            self.want.push(texels);
        }
    }

    /// glTexSubImage2D of a box. Returns the texels tiled inside the call.
    fn sub(&mut self, level: u32, [x, y, w, h]: [u32; 4]) -> u64 {
        let px = self.pixels(w * h);
        let before = tiled_texels();
        // SAFETY: plain GL calls; `px` holds the box.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, self.name);
            glTexSubImage2D(
                GL_TEXTURE_2D,
                level as GLint,
                x as GLint,
                y as GLint,
                w as GLsizei,
                h as GLsizei,
                self.format,
                GL_UNSIGNED_BYTE,
                px.as_ptr() as *const c_void,
            );
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        let tiled = tiled_texels() - before;
        let (lw, cpp) = (self.size(level).0, self.cpp as usize);
        for (i, p) in px.chunks(upload_bytes(self.format)).enumerate() {
            let at = ((y + i as u32 / w) * lw + x + i as u32 % w) as usize * cpp;
            self.want[level as usize][at..at + cpp].copy_from_slice(&stored(self.format, p));
        }
        tiled
    }

    /// Record a draw sampling the texture. Returns the texels tiled for it.
    fn draw(&self) -> u64 {
        static PROGRAM: OnceLock<GLuint> = OnceLock::new();
        let before = tiled_texels();
        // SAFETY: plain GL calls on live names.
        unsafe {
            glViewport(0, 0, CANVAS.0, CANVAS.1);
            glUseProgram(*PROGRAM.get_or_init(|| program(SAMPLE_VS, SAMPLE_FS)));
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, self.name);
        }
        draw_quad();
        tiled_texels() - before
    }

    /// The sampled levels of a tiled image of the texture, untiled.
    fn untile(&self, (level_0, memory): &Memory) -> Vec<Vec<u8>> {
        let mut l = V3dTexLayout::default();
        // SAFETY: a live layout.
        assert!(unsafe { v3d_tex_layout(self.w, self.h, self.levels, self.cpp, &mut l) });
        let image = &memory[level_0 - l.slices[0].offset as usize..];
        assert!(image.len() >= l.size as usize);
        (0..self.levels)
            .map(|level| {
                let (w, h) = self.size(level);
                let mut out = vec![0u8; (w * h * self.cpp) as usize];
                // SAFETY: `image` holds the layout's bytes, `out` the level's rows.
                assert!(unsafe {
                    v3d_tex_load_box(image.as_ptr(), &l, level, 0, 0, w, h, out.as_mut_ptr(), w * self.cpp)
                });
                out
            })
            .collect()
    }
}

/// Finish every job; what each textured draw since the last call sampled:
/// the image's address and its memory.
fn finish_all() -> Vec<(u32, Memory)> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| core::mem::take(&mut p.sampled))
}

/// The waits for the GPU since the process started.
fn waits() -> usize {
    with_platform(|p| p.events.iter().filter(|e| matches!(e, Ev::Wait(_))).count())
}

/// (boxes tiled in place, boxes tiled into a new copy) while `f` ran.
fn patches<R>(f: impl FnOnce() -> R) -> (R, (u32, u32)) {
    let a = v3d_tex_patches();
    let r = f();
    let b = v3d_tex_patches();
    (r, (b.0 - a.0, b.1 - a.1))
}

/// A texture drawn once, its job finished: an idle kept copy. Returns the
/// copy's address too.
fn idle(format: GLenum, cpp: u32, w: u32, h: u32, levels: u32) -> (Tex, u32) {
    let t = Tex::new(format, cpp, w, h, levels);
    t.draw();
    let s = finish_all();
    assert!(t.untile(&s.last().unwrap().1) == t.want, "the first draw");
    let image = s.last().unwrap().0;
    (t, image)
}

/// A framebuffer whose colour attachments are level 0 of `targets`, each a
/// draw buffer. Left bound.
fn framebuffer(targets: &[&Tex]) -> GLuint {
    let mut fbo = 0;
    let bufs: Vec<GLenum> = (0..targets.len() as GLenum).map(|n| GL_COLOR_ATTACHMENT0 + n).collect();
    // SAFETY: plain GL calls on live names.
    unsafe {
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for (t, &at) in targets.iter().zip(&bufs) {
            glFramebufferTexture2D(GL_FRAMEBUFFER, at, GL_TEXTURE_2D, t.name, 0);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{:?}", logs());
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    fbo
}

/// Render `texel` into every attachment of `fbo` (a clear); the window is
/// bound afterwards.
fn render(fbo: GLuint, texel: [u8; 4]) {
    let [r, g, b, a] = texel.map(|v| f32::from(v) / 255.0);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glClearColor(r, g, b, a);
        glClear(GL_COLOR_BUFFER_BIT);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
}

/* ---- the tests ----------------------------------------------------------------- */

/// No job samples the copy: the box goes into it, 64 texels and no more, and
/// the draw tiles nothing.
#[test]
fn an_idle_copy_takes_the_box_in_place() {
    let _g = rig();
    let (mut t, image) = idle(GL_RGBA, 4, 128, 128, 1);
    for n in 0..3 {
        let (tiled, how) = patches(|| t.sub(0, [16 + 8 * n, 32, 8, 8]));
        assert_eq!((tiled, how), (64, (1, 0)), "update {n}");
        assert_eq!(t.draw(), 0, "update {n}: the draw found the copy");
        let s = finish_all();
        assert_eq!((s.len(), s[0].0), (1, image), "the same copy");
        assert!(t.untile(&s[0].1) == t.want, "update {n}");
    }
}

/// An upload marks its copy as recently used, which is not a draw sampling
/// it: a copy made by glTexImage2D and never drawn takes the box in place.
#[test]
fn a_copy_made_at_the_upload_and_not_drawn_yet_is_idle() {
    let _g = rig();
    let mut t = Tex::new(GL_RGBA, 4, 64, 64, 1);
    assert_eq!(patches(|| t.sub(0, [4, 4, 4, 4])), (16, (1, 0)));
    assert_eq!(t.draw(), 0);
    assert!(t.untile(&finish_all()[0].1) == t.want);
}

/// The job being recorded samples the copy: its earlier draw keeps the old
/// texels, the draw after the update has the new ones, and a second box
/// before that draw goes into the new copy in place.
#[test]
fn a_copy_the_open_job_samples_is_left_to_the_earlier_draw() {
    let _g = rig();
    let (mut t, image) = idle(GL_RGBA, 4, 128, 128, 1);
    assert_eq!(t.draw(), 0);
    let old = t.want.clone();
    let waited = waits();
    assert_eq!(patches(|| t.sub(0, [40, 8, 32, 32])), (1024, (0, 1)));
    assert_eq!(patches(|| t.sub(0, [0, 120, 8, 8])), (64, (1, 0)), "the new copy is not sampled yet");
    assert_eq!(t.draw(), 0);
    assert_eq!(waits(), waited, "no wait");
    assert_eq!(with_platform(|p| (p.open_draws.len(), p.sampled.len())), (2, 0), "one job holds both draws");
    let s = finish_all();
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].0, image);
    assert_ne!(s[1].0, image);
    assert!(t.untile(&s[0].1) == old, "the earlier draw samples the old texels");
    assert!(t.untile(&s[1].1) == t.want, "the later draw samples the new ones");
}

/// A submitted job still runs with the copy: the same, without waiting for
/// it. Once it has run, its copy's successor is idle again.
#[test]
fn a_copy_a_job_in_flight_samples_is_left_to_that_job() {
    let _g = rig();
    let (mut t, image) = idle(GL_RGBA, 4, 128, 128, 1);
    assert_eq!(t.draw(), 0);
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
    let old = t.want.clone();
    let waited = waits();
    assert!(with_platform(|p| p.inflight.is_some() && p.open_draws.is_empty()), "in flight, none open");
    assert_eq!(patches(|| t.sub(0, [64, 64, 16, 16])), (256, (0, 1)));
    assert_eq!(t.draw(), 0);
    assert_eq!(waits(), waited, "no wait");
    assert!(with_platform(|p| p.inflight.is_some() && p.sampled.is_empty()), "still in flight");
    let s = finish_all();
    assert_eq!(s.len(), 2);
    assert_eq!(s[0].0, image);
    assert!(t.untile(&s[0].1) == old, "the job in flight samples the old texels");
    assert!(t.untile(&s[1].1) == t.want);
    assert_eq!(patches(|| t.sub(0, [0, 0, 4, 4])), (16, (1, 0)), "idle once the jobs have run");
}

/// Boxes that start or end inside a utile, a UIF block or a tile column, up
/// to the edges of a texture whose own size is no multiple of a tile: the
/// texels around each box stay. Idle and busy copies.
#[test]
fn boxes_off_the_tile_grid_change_their_own_texels_alone() {
    let _g = rig();
    for (w, h) in [(101, 67), (13, 9), (64, 5)] {
        let (mut t, _) = idle(GL_RGBA, 4, w, h, 1);
        let boxes = [
            [0, 0, 1, 1],
            [w - 1, h - 1, 1, 1],
            [3, 1, 7, 3],
            [w / 2 - 1, h / 2, w - w / 2 + 1, h - h / 2],
            [0, h - 2, w, 1],
            [w - 3, 0, 1, h],
        ];
        for busy in [false, true] {
            for b in boxes {
                if busy {
                    t.draw();
                }
                let n = u64::from(b[2]) * u64::from(b[3]);
                let how = if busy { (0, 1) } else { (1, 0) };
                assert_eq!(patches(|| t.sub(0, b)), (n, how), "{w}x{h} {b:?}");
                assert_eq!(t.draw(), 0, "{w}x{h} {b:?}");
                let s = finish_all();
                assert!(t.untile(&s.last().unwrap().1) == t.want, "{w}x{h} {b:?} busy {busy}");
            }
        }
    }
}

/// A texture sampled with its mip chain: a box of any level, and a whole
/// level above 0, go into that level of the copy. A write of all of level 0
/// is left to the draw, which tiles every level.
#[test]
fn a_mipmapped_texture_takes_the_box_into_its_level() {
    let _g = rig();
    let (mut t, _) = idle(GL_RGBA, 4, 128, 64, 8);
    for busy in [false, true] {
        for (level, b) in
            [(0, [33, 17, 30, 9]), (1, [5, 6, 7, 8]), (2, [0, 0, 32, 16]), (5, [1, 0, 2, 2]), (7, [0, 0, 1, 1])]
        {
            if busy {
                t.draw();
            }
            let old = t.want.clone();
            let n = u64::from(b[2]) * u64::from(b[3]);
            let how = if busy { (0, 1) } else { (1, 0) };
            assert_eq!(patches(|| t.sub(level, b)), (n, how), "level {level}");
            assert_eq!(t.draw(), 0, "level {level}");
            let s = finish_all();
            if busy {
                assert!(t.untile(&s[0].1) == old, "level {level}: the earlier draw");
            }
            assert!(t.untile(&s.last().unwrap().1) == t.want, "level {level} busy {busy}");
        }
    }
    assert_eq!(patches(|| t.sub(0, [0, 0, 128, 64])), (0, (0, 0)));
    assert_eq!(t.draw(), t.all());
    assert!(t.untile(&finish_all()[0].1) == t.want);
}

/// A write to a level the copy does not hold (no mipmap filter: level 0
/// alone) changes none of its texels: nothing is tiled, then or at the draw.
#[test]
fn a_level_no_draw_samples_costs_nothing() {
    let _g = rig();
    let (mut t, _) = idle(GL_RGBA, 4, 64, 64, 7);
    // SAFETY: a plain GL call on the bound texture.
    unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint) };
    t.levels = 1;
    assert_eq!(t.draw(), 64 * 64, "level 0 alone is another copy");
    finish_all();
    assert_eq!(patches(|| t.sub(3, [1, 1, 4, 4])), (0, (0, 0)));
    assert_eq!(t.draw(), 0);
    assert!(t.untile(&finish_all()[0].1) == t.want[..1]);
}

/// Formats whose stored texels are not the caller's rows, or not four bytes:
/// the box is tiled from the GL core's storage.
#[test]
fn a_converted_or_narrow_format_is_tiled_from_the_storage() {
    let _g = rig();
    for (format, cpp) in [(GL_RGB, 4), (GL_LUMINANCE, 1), (GL_LUMINANCE_ALPHA, 2)] {
        for levels in [1, 7] {
            let (mut t, _) = idle(format, cpp, 77, 40, levels);
            for busy in [false, true] {
                if busy {
                    t.draw();
                }
                let old = t.want.clone();
                let level = levels / 6;
                let how = if busy { (0, 1) } else { (1, 0) };
                assert_eq!(patches(|| t.sub(level, [3, 5, 13, 4])), (52, how), "0x{format:x}");
                assert_eq!(t.draw(), 0, "0x{format:x}");
                let s = finish_all();
                if busy {
                    assert!(t.untile(&s[0].1) == old, "0x{format:x}: the earlier draw");
                }
                assert!(t.untile(&s.last().unwrap().1) == t.want, "0x{format:x} busy {busy}");
            }
        }
    }
}

/// A write that reaches the backend by its stamp alone (glCopyTexSubImage2D)
/// makes the copy lack more than the next box: the box is not tiled into it,
/// and the draw tiles the whole texture. A write to another texture in
/// between moves no stamp of this one.
#[test]
fn a_box_after_a_write_the_backend_was_not_told_of_is_left_to_the_draw() {
    let _g = rig();
    let (mut t, _) = idle(GL_RGBA, 4, 64, 64, 1);
    let mut other = Tex::new(GL_RGBA, 4, 16, 16, 1);
    other.sub(0, [0, 0, 2, 2]);
    assert_eq!(patches(|| t.sub(0, [8, 8, 8, 8])), (64, (1, 0)), "the other texture's writes do not count");
    // SAFETY: plain GL calls on the bound texture; a 4x4 box of the window.
    unsafe {
        glCopyTexSubImage2D(GL_TEXTURE_2D, 0, 32, 32, 0, 0, 4, 4);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    assert_eq!(patches(|| t.sub(0, [0, 0, 8, 8])), (0, (0, 0)));
    assert_eq!(t.draw(), t.all());
    let got = t.untile(&finish_all().last().unwrap().1);
    let outside = |i: usize| {
        let (x, y) = (i % 64, i / 64);
        !((32..36).contains(&x) && (32..36).contains(&y))
    };
    let same = |i: usize| got[0][i * 4..i * 4 + 4] == t.want[0][i * 4..i * 4 + 4];
    assert!((0..64 * 64).filter(|&i| outside(i)).all(same), "both boxes are in, whatever the copy wrote");
}

/// No memory for a second copy while a job samples the first: the update
/// tiles nothing and raises no error, the earlier draw keeps its texels, and
/// the next draw tiles the whole texture as before.
#[test]
fn no_memory_for_a_second_copy_leaves_the_update_to_the_draw() {
    let _g = rig();
    let (mut t, _) = idle(GL_RGBA, 4, 64, 64, 1);
    t.draw();
    let old = t.want.clone();
    with_platform(|p| p.full = true);
    let r = patches(|| t.sub(0, [8, 8, 8, 8]));
    with_platform(|p| p.full = false);
    assert_eq!(r, (0, (0, 0)));
    assert_eq!(t.draw(), t.all());
    let s = finish_all();
    assert!(t.untile(&s[0].1) == old);
    assert!(t.untile(&s[1].1) == t.want);
}

/// glGenerateMipmap made by the TFU gives the texture new levels and no new
/// stamp: the copy tiled before it must not take a later box, whose texture
/// it lacks the new levels of. A box of level 0, and of a level above it.
#[test]
fn a_box_after_a_chain_the_tfu_made_is_left_to_the_draw() {
    let _g = rig();
    for (level, b) in [(0, [8, 16, 8, 8]), (3, [1, 2, 4, 4])] {
        let mut t = Tex::new(GL_RGBA, 4, 64, 64, 7);
        let fbo = framebuffer(&[&t]);
        render(fbo, [10, 20, 30, 255]);
        t.draw(); /* registers the render image */
        render(fbo, [200, 100, 50, 255]);
        t.want[0] = [200, 100, 50, 255].repeat(64 * 64);
        assert_eq!(t.draw(), t.all(), "a copy of the new level 0 and the old levels");
        assert!(t.untile(&finish_all().last().unwrap().1) == t.want);
        let chains = with_platform(|p| p.chains);
        // SAFETY: plain GL calls.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, t.name);
            glGenerateMipmap(GL_TEXTURE_2D);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        }
        assert_eq!(with_platform(|p| p.chains), chains + 1, "the TFU made the chain: {:?}", logs());
        for l in 1..7 {
            let (w, h) = t.size(l);
            t.want[l as usize] = [200, 100, 50, 255].repeat((w * h) as usize);
        }
        assert_eq!(patches(|| t.sub(level, b)), (0, (0, 0)), "level {level}");
        assert_eq!(t.draw(), t.all(), "level {level}");
        assert!(t.untile(&finish_all().last().unwrap().1) == t.want, "level {level}");
    }
}

/// A job renders into each colour attachment, not the first alone: the copy
/// of a texture at any of them is out of date, for a draw and for a box.
#[test]
fn a_box_after_a_render_into_any_attachment_is_left_to_the_draw() {
    let _g = rig();
    let mut max = 0;
    // SAFETY: a live out-parameter.
    unsafe { glGetIntegerv(GL_MAX_DRAW_BUFFERS, &mut max) };
    assert!(max >= 2, "several draw buffers");
    for boxed in [false, true] {
        let mut ts: Vec<Tex> = (0..max).map(|_| idle(GL_RGBA, 4, 64, 64, 1).0).collect();
        let fbo = framebuffer(&ts.iter().collect::<Vec<_>>());
        render(fbo, [7, 70, 170, 255]);
        for (n, t) in ts.iter_mut().enumerate() {
            t.want[0] = [7, 70, 170, 255].repeat(64 * 64);
            if boxed {
                assert_eq!(patches(|| t.sub(0, [8, 8, 8, 8])), (0, (0, 0)), "attachment {n}");
            }
            assert_eq!(t.draw(), t.all(), "attachment {n}, boxed {boxed}");
            assert!(t.untile(&finish_all().last().unwrap().1) == t.want, "attachment {n}, boxed {boxed}");
        }
    }
}

/// A draw that samples level 1 of the texture its job renders level 0 of
/// makes a copy while the job is open, with level 0 from before the job: the
/// copy goes when the job is submitted.
#[test]
fn a_copy_made_while_its_texture_is_rendered_does_not_outlive_the_job() {
    let _g = rig();
    for boxed in [false, true] {
        let (mut t, _) = idle(GL_RGBA, 4, 64, 64, 7);
        framebuffer(&[&t]);
        // SAFETY: plain GL calls.
        unsafe {
            glClearColor(0.0, 1.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            glBindTexture(GL_TEXTURE_2D, t.name);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 1);
        }
        assert_ne!(t.draw(), 0, "a copy made in the open job");
        // SAFETY: plain GL calls.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_BASE_LEVEL, 0);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
        t.want[0] = [0, 255, 0, 255].repeat(64 * 64);
        if boxed {
            assert_eq!(patches(|| t.sub(0, [8, 8, 8, 8])), (0, (0, 0)));
        }
        assert_eq!(t.draw(), t.all(), "boxed {boxed}");
        assert!(t.untile(&finish_all().last().unwrap().1) == t.want, "boxed {boxed}");
    }
}
