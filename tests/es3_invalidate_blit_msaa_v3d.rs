// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3 `fbo.invalidate.{whole,sub}.unbind_blit_msaa_{color,depth,
//! stencil,depth_stencil}` on the V3D 4.2 with `msaa-fbo`, through the GL
//! API, the real GL core and the real V3D back end on the host (plan #592,
//! item fix-invalidate-blit-msaa; RC8, issue #339).
//!
//! The cases (VK-GL-CTS es3fFboInvalidateTests.cpp,
//! InvalidateFboUnbindBlitCase and InvalidateSubFboUnbindBlitCase, 4
//! samples): the window is cleared; a 4x FBO of an RGBA8 renderbuffer and a
//! DEPTH24_STENCIL8 renderbuffer attached at GL_DEPTH_ATTACHMENT and
//! GL_STENCIL_ATTACHMENT apart is cleared and drawn with the depth test and
//! stencil REPLACE 1; the attachments of the case are invalidated (`whole`:
//! glInvalidateFramebuffer; `sub`: glInvalidateSubFramebuffer of the left
//! half); framebuffer 0 is bound for drawing and the buffers NOT invalidated
//! are blitted GL_NEAREST from the 4x FBO into the window (`whole`: the frame;
//! `sub`: the right half), a resolve; then the window is drawn into with
//! the depth and stencil tests against what was blitted.
//!
//! What tests/es3_msaa_v3d_invalidate.rs (4x invalidate, resolve into a 1x
//! FBO, colour only) and tests/es3_invalidate_blit_v3d.rs (1x depth/stencil
//! FBO into the window) do not cover, and this file does: a depth/stencil
//! blit whose source is a 4x renderbuffer and whose destination is the
//! window, after an invalidate of the other attachments.
//!
//! The defect it found: `v3d_depth_resolve` and `v3d_stencil_resolve`
//! (src/v3d/backend.rs) answered 1 ("nothing to read") for a 4x buffer, so
//! the GL core's blit (src/gl/blit.rs `copy_depth`) copied no depth or
//! stencil into the window, without an error, and the window's later tested
//! draws saw its own clear: six of the eight cases blit a plane. The fix
//! reads sample 0 of each pixel out of the kept 4x samples
//! (`zs_msaa_sample0`): Mesa's v3d resolves Z/S by a store of decimate
//! SAMPLE_0, and the 4x layout puts sample s of pixel (x, y) at
//! (2x + (s & 1), 2y + (s >> 1)) of the doubled image (Mesa's
//! v3d_nir_lower_txf_ms.c). docs/notes/es3-msaa-renderbuffers.md (f1).
//!
//! The rig is tests/es3_invalidate_blit_v3d.rs's: the job builder stood in
//! for, the tile rule faked. Its "GPU" leaves, in every job that stores its
//! depth/stencil, a word per sample (4x) or per pixel (1x), laid out as
//! `zs_buf` laid the buffer out, and in a 4x job's colour target the
//! resolved colour of every pixel. Pinned: the GL errors (none); the 4x job
//! (`msaa`, its samples buffer, depth/stencil cleared not loaded and
//! stored); the window's planes after the blit (sample 0 where a plane was
//! blitted, its own values elsewhere) and colour (the resolved colour where
//! it was blitted); the window job after the blit (1x, loading its
//! depth/stencil). Which sample the TLB stores where, and the pixels the
//! later window draws give, are BOARD-UNVERIFIED (no reTerminal or Pi 4 run).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_invalidate_blit_msaa_v3d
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_invalidate_blit_msaa_v3d");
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
    if c.zs_store && c.zs_address != 0 {
        let l = zs_layout(w, h, t.msaa);
        assert_eq!(c.zs_memory_format, l.slices[0].tiling, "the store's memory format is the layout's tiling");
        let words: Vec<u32> = if t.msaa {
            plane(2 * w, 2 * h, |sx, sy| sample_word(fence, sx / 2, sy / 2, (sx & 1) | ((sy & 1) << 1)))
        } else {
            plane(w, h, |x, y| pixel_word(fence, x, y))
        };
        let row = if t.msaa { 2 * w } else { w } * 4;
        with_platform(|p| {
            let image = platform_cpu(p, u64::from(c.zs_address), l.size as usize);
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
fn window_id() -> u32 {
    let c = context::current().expect("a current context");
    assert!(c.default_surface_valid);
    0x8000_0000 | (c.default_surface.gpu >> 12) as u32
}

/// The id the back end keeps renderbuffer `rb`'s depth and stencil under.
fn ds_id(rb: GLuint) -> u32 {
    let c = context::current().expect("a current context");
    let slot = names::slot_of(c, Kind::Renderbuffer, rb).expect("a renderbuffer name");
    context::ds_object_id(c.renderbuffer_object(slot).expect("a renderbuffer").serial, false)
}

/// The window's planes and colour as they are now (GL order: the window is
/// y-up), every job waited for.
#[derive(Clone, Debug, PartialEq)]
struct Window {
    depth: Vec<f32>,
    stencil: Vec<u8>,
    colour: Vec<[u8; 4]>,
}

fn window() -> Window {
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let id = window_id();
    let mut depth = vec![-1.0f32; (W * H) as usize];
    let mut stencil = vec![0xeeu8; (W * H) as usize];
    let mut colour = vec![[0xaau8; 4]; (W * H) as usize];
    // SAFETY: `H` rows of `W` elements each; framebuffer 0 is read.
    unsafe {
        assert_eq!(v3d_depth_resolve(id, depth.as_mut_ptr(), W, H, W), 0, "the window's depth: {:?}", logs());
        assert_eq!(v3d_stencil_resolve(id, stencil.as_mut_ptr(), W, H, W), 0, "the window's stencil: {:?}", logs());
        glBindFramebuffer(GL_READ_FRAMEBUFFER, 0);
        glReadPixels(0, 0, W as i32, H as i32, GL_RGBA, GL_UNSIGNED_BYTE, colour.as_mut_ptr() as *mut c_void);
    }
    assert_eq!(err(), GL_NO_ERROR, "reading the window back");
    Window { depth, stencil, colour }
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

/* ---- one case ---------------------------------------------------------------- */

const COLOR: GLbitfield = GL_COLOR_BUFFER_BIT;
const DEPTH: GLbitfield = GL_DEPTH_BUFFER_BIT;
const STENCIL: GLbitfield = GL_STENCIL_BUFFER_BIT;
const ALL: GLbitfield = COLOR | DEPTH | STENCIL;
/// 24-bit depth: the unit the buffer holds.
const UNORM: f32 = 16_777_215.0;

/// getFBODiscardAttachments: the attachment points of `bits`.
fn discard_attachments(bits: GLbitfield) -> Vec<GLenum> {
    let mut a = Vec::new();
    if bits & COLOR != 0 {
        a.push(GL_COLOR_ATTACHMENT0);
    }
    if bits & DEPTH != 0 {
        a.push(GL_DEPTH_ATTACHMENT);
    }
    if bits & STENCIL != 0 {
        a.push(GL_STENCIL_ATTACHMENT);
    }
    a
}

/// What one case left.
struct Case {
    /// The 4x job of the FBO's draw, and its fence.
    ms_job: SeenJob,
    ms_fence: usize,
    /// The window before the 4x FBO was made, and after the blit.
    before: Window,
    after: Window,
    /// The window's job of the tested draw after the blit.
    window_job: SeenJob,
    /// The renderbuffer's id with the back end, and the planes it still
    /// holds after the blit (None: the back end holds nothing for it).
    ds_id: u32,
}

/// The blit's rectangle: x0..x1 (every row).
fn blit_x(sub: bool) -> (u32, u32) {
    if sub {
        (W / 2, W)
    } else {
        (0, W)
    }
}

/// The sequence of the case `invalidate` (the bits whose attachments are
/// invalidated), `sub` or whole, as es3fFboInvalidateTests.cpp runs it with 4
/// samples; every GL call answers GL_NO_ERROR.
fn run(invalidate: GLbitfield, sub: bool) -> Case {
    let what = format!("invalidate {invalidate:#x}, sub {sub}");
    let (prog, loc) = flat_program();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(ALL);
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the window clear");
    let before = window();

    let (mut fbo, mut rbs) = (0, [0u32; 2]);
    // SAFETY: room for the names; plain GL calls.
    unsafe {
        glGenRenderbuffers(2, rbs.as_mut_ptr());
        glBindRenderbuffer(GL_RENDERBUFFER, rbs[0]);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, W as i32, H as i32);
        glBindRenderbuffer(GL_RENDERBUFFER, rbs[1]);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_DEPTH24_STENCIL8, W as i32, H as i32);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rbs[0]);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rbs[1]);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rbs[1]);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}: {:?}", logs());
        let mut samples = 0;
        glGetIntegerv(GL_SAMPLES, &mut samples);
        assert_eq!(samples, 4, "{what}: the FBO's GL_SAMPLES");
        glClear(ALL);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the FBO's set-up");
    let first_job = jobs().len();
    draw_quad(loc, [1.0, 0.0, 0.0, 1.0], -1.0, 1.0);
    assert_eq!(err(), GL_NO_ERROR, "{what}: the FBO's draw");

    let atts = discard_attachments(invalidate);
    // SAFETY: the list lives for the call.
    unsafe {
        if sub {
            glInvalidateSubFramebuffer(GL_FRAMEBUFFER, atts.len() as i32, atts.as_ptr(), 0, 0, W as i32 / 2, H as i32);
        } else {
            glInvalidateFramebuffer(GL_FRAMEBUFFER, atts.len() as i32, atts.as_ptr());
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the invalidate");
    let (x0, x1) = blit_x(sub);
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, 0);
        glBlitFramebuffer(
            x0 as i32,
            0,
            x1 as i32,
            H as i32,
            x0 as i32,
            0,
            x1 as i32,
            H as i32,
            ALL & !invalidate,
            GL_NEAREST,
        );
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the resolve blit: {:?}", logs());
    // SAFETY: plain GL call.
    unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, 0) };
    let after = window();

    /* the 4x job: the one job of the FBO's draw */
    let (ms_job, ms_fence) = {
        let js = jobs();
        let ms: Vec<_> = (first_job..js.len()).filter(|&i| js[i].target.msaa).collect();
        assert_eq!(ms.len(), 1, "{what}: one 4x job: {:?}", &js[first_job..]);
        (js[ms[0]].clone(), ms[0] + 1)
    };

    /* the window's tested draw after the blit (dEQP's last quad) */
    let mark = jobs().len();
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDepthFunc(GL_LESS);
        glStencilFunc(GL_EQUAL, 1, 0xff);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE);
    }
    draw_quad(loc, [0.0, 0.0, 1.0, 1.0], 0.0, 0.0);
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glDisable(GL_BLEND);
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the window's tested draw");
    let window_job = {
        let js = jobs();
        assert_eq!(js.len(), mark + 1, "{what}: one window job: {:?}", &js[mark..]);
        js[mark].clone()
    };

    let id = ds_id(rbs[1]);
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteRenderbuffers(2, rbs.as_ptr());
        glUseProgram(0);
        glDeleteProgram(prog);
    }
    Case { ms_job, ms_fence, before, after, window_job, ds_id: id }
}

/// The case: the GL errors (none, asserted in `run`), the 4x job, the window
/// after the blit and the window job after it.
fn case(invalidate: GLbitfield, sub: bool) {
    let _g = rig();
    let r = run(invalidate, sub);
    let what = format!("invalidate {invalidate:#x}, sub {sub}");
    let blitted = ALL & !invalidate;

    /* the 4x job: its samples buffer, one draw, depth/stencil cleared (not
     * loaded) and stored; the invalidate came after its draw, so it stored
     * everything (an invalidate that names an object flushes the open job
     * that draws into it first, src/v3d/backend.rs `v3d_attachment_gone`) */
    let t = r.ms_job.target;
    let c = r.ms_job.clear.expect("the 4x job ended");
    assert!(t.msaa && t.ms_address != 0 && t.address != 0, "{what}: {t:?}");
    assert_eq!((t.width, t.height, r.ms_job.draws), (W, H, 1), "{what}: {t:?}");
    assert!(!c.load_rt0, "{what}: new storage, cleared: {c:?}");
    assert!(c.zs_address != 0 && !c.zs_load && c.zs_store, "{what}: depth/stencil cleared and stored: {c:?}");
    assert_eq!((c.z, c.stencil), (1.0, 0), "{what}: the clear values");

    /* the window after the blit: inside the blit's rectangle each blitted
     * plane is the source's sample 0 and the colour its resolved colour;
     * everything else is as the window was */
    let (x0, x1) = blit_x(sub);
    let f = r.ms_fence;
    for y in 0..H {
        for x in 0..W {
            let i = (y * W + x) as usize;
            let inside = (x0..x1).contains(&x);
            let s0 = sample_word(f, x, y, 0);
            let want_depth = if inside && blitted & DEPTH != 0 { (s0 >> 8) as f32 / UNORM } else { r.before.depth[i] };
            let want_stencil = if inside && blitted & STENCIL != 0 { (s0 & 0xff) as u8 } else { r.before.stencil[i] };
            let want_colour =
                if inside && blitted & COLOR != 0 { resolved_colour(f, x, y) } else { r.before.colour[i] };
            assert!(
                (r.after.depth[i] - want_depth).abs() <= 0.5 / UNORM,
                "{what}: window depth at ({x}, {y}): {} want {want_depth}",
                r.after.depth[i]
            );
            assert_eq!(r.after.stencil[i], want_stencil, "{what}: window stencil at ({x}, {y})");
            assert_eq!(r.after.colour[i], want_colour, "{what}: window colour at ({x}, {y})");
        }
    }

    /* the window's tested draw: a 1x job of the window's own buffer that
     * loads the depth/stencil a blit wrote; with no plane blitted the window
     * still holds only its clear (depth 1.0, stencil 0), which the job
     * starts from instead of loading it */
    let wt = r.window_job.target;
    let wc = r.window_job.clear.expect("the window job ended");
    assert!(!wt.msaa && (wt.width, wt.height) == (W, H), "{what}: {wt:?}");
    assert!(wc.zs_address != 0 && wc.zs_address != c.zs_address, "{what}: the window's own buffer: {wc:?}");
    if blitted & (DEPTH | STENCIL) != 0 {
        assert!(wc.zs_load, "{what}: the window job loads the blitted depth/stencil: {wc:?}");
    } else {
        assert!(!wc.zs_load && wc.z == 1.0 && wc.stencil == 0, "{what}: the window's clear: {wc:?}");
    }

    /* the renderbuffer is deleted: the back end holds nothing for it */
    let mut d = [0.0f32; 1];
    // SAFETY: one element.
    assert_eq!(unsafe { v3d_depth_resolve(r.ds_id, d.as_mut_ptr(), 1, 1, 1) }, 1, "{what}: freed");
}

#[test]
fn whole_unbind_blit_msaa_color() {
    case(COLOR, false);
}

#[test]
fn whole_unbind_blit_msaa_depth() {
    case(DEPTH, false);
}

#[test]
fn whole_unbind_blit_msaa_stencil() {
    case(STENCIL, false);
}

#[test]
fn whole_unbind_blit_msaa_depth_stencil() {
    case(DEPTH | STENCIL, false);
}

#[test]
fn sub_unbind_blit_msaa_color() {
    case(COLOR, true);
}

#[test]
fn sub_unbind_blit_msaa_depth() {
    case(DEPTH, true);
}

#[test]
fn sub_unbind_blit_msaa_stencil() {
    case(STENCIL, true);
}

#[test]
fn sub_unbind_blit_msaa_depth_stencil() {
    case(DEPTH | STENCIL, true);
}

/// The sample the depth/stencil resolve keeps, directly: a 4x D24S8
/// renderbuffer drawn once with the depth test and stencil REPLACE (so the
/// back end holds both planes as stored, not as their clear) reads back (`v3d_depth_resolve`,
/// `v3d_stencil_resolve`) as sample 0 of each pixel, never another sample
/// (each differs in both planes); before the fix both answered 1.
#[test]
fn a_4x_depth_stencil_reads_back_as_sample_0() {
    let _g = rig();
    let (_prog, loc) = flat_program();
    let (mut fbo, mut rbs) = (0, [0u32; 2]);
    // SAFETY: room for the names; plain GL calls.
    unsafe {
        glGenRenderbuffers(2, rbs.as_mut_ptr());
        glBindRenderbuffer(GL_RENDERBUFFER, rbs[0]);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_RGBA8, W as i32, H as i32);
        glBindRenderbuffer(GL_RENDERBUFFER, rbs[1]);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, 4, GL_DEPTH24_STENCIL8, W as i32, H as i32);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rbs[0]);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rbs[1]);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glClear(ALL);
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        glStencilFunc(GL_ALWAYS, 1, 0xff);
    }
    let first = jobs().len();
    draw_quad(loc, [1.0, 0.0, 0.0, 1.0], -1.0, 1.0);
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let fence = {
        let js = jobs();
        let ms: Vec<_> = (first..js.len()).filter(|&i| js[i].target.msaa).collect();
        assert_eq!(ms.len(), 1, "{:?}", &js[first..]);
        ms[0] + 1
    };
    let id = ds_id(rbs[1]);
    let mut depth = vec![-1.0f32; (W * H) as usize];
    let mut stencil = vec![0u8; (W * H) as usize];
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
    /* a clipped read (the caller's rectangle smaller than the buffer, a
     * wider pitch) takes the same values */
    let mut part = vec![-1.0f32; 8 * 3];
    // SAFETY: 3 rows of 8 floats.
    assert_eq!(unsafe { v3d_depth_resolve(id, part.as_mut_ptr(), 5, 3, 8) }, 0);
    for y in 0..3 {
        for x in 0..8 {
            let want = if x < 5 { (sample_word(fence, x, y, 0) >> 8) as f32 / UNORM } else { -1.0 };
            assert_eq!(part[(y * 8 + x) as usize], want, "clipped read at ({x}, {y})");
        }
    }
    // SAFETY: names this test made.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteRenderbuffers(2, rbs.as_ptr());
        glUseProgram(0);
    }
}
