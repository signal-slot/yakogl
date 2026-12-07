// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The 32 dEQP-GLES3 gradient look-ups on a 3D sampler, built and drawn on the
//! V3D through the GL API, the real GL core, the real V3D back end and the
//! REAL job builder (plan #432 item v3d-texgrad3d-rc2). HOST-ONLY: no board
//! ran this.
//!
//! The host dEQP-GLES3 run at `26d1c4a2` (2026-11-13, `MODULE=gles3 GPU=v3d
//! tools/cts/host-deqp-run.sh`, docs/es3/host-gles3-notpass.tsv) had the 32
//! cases `shaders.texture_functions.texture(proj)?grad(offset)?.[iu]?sampler3d_*`
//! end in "draw: glGetError() returned GL_INVALID_OPERATION" (rc RC2, owned by
//! no plan in docs/es3/host-gles3-owners.tsv, "cause not read to the line").
//! The cause: a gradient look-up's level is computed in the shader (the V3D
//! 4.2 TMU has no gradient operand; `grad_lod` in
//! src/shaderc/online/v3d/prepare.rs, docs/notes/v3d-qpu-grad.md), with each
//! gradient lane scaled by the base level's size on that axis, so a 3D
//! sampler's program reads the depth word (`QUNIFORM_TEXTURE_DEPTH`, 46). The
//! job builder's uniform switch (`driver/src/v3d/v3d_job.c`) had no case for
//! 46 then: its `default:` set `bad_field`, `v3d_job_draw` answered -ENOTSUP
//! and the GL core raised GL_INVALID_OPERATION. `298fe11c` (2026-11-20, plan
//! #380; tests/es3_texsize3d_v3d.rs reads the switch's text) added cases 46
//! and 47, after the 26d1c4a2 run and before this file; the filtered host run
//! of the four grad groups at `63e18b57` has none of the 32 rows refused.
//!
//! This file is the guard at the draw: every one of the 32 programs, rebuilt
//! as dEQP writes it (VK-GL-CTS 93bca01 es3fShaderTextureFunctionTests.cpp,
//! the generator of tests/es3_texfunc_v3d.rs's `sources`), compiles and links
//! through the GL API, and one draw of it into a framebuffer object, with a
//! complete mipmapped 3D texture of the sampler's kind bound (RGBA8, RGBA16F,
//! RGBA8I, RGBA8UI as dEQP's fixed, float, int and uint cases), raises no GL
//! error, is not refused by the back end (its refused-draw count, the log) and
//! is taken by the real job builder (`v3d_job_draw` answers `V3D_JOB_OK`, one
//! job with one draw). The GPU is stood in for: the job ends at once and
//! nothing is drawn or read back; the pixels are the board's to check.
//!
//! The rig is tests/es3_precision_target_v3d.rs's (the real
//! `driver/src/v3d/v3d_job.c`, `v3d_frame.c` and `v3d_tex.c`, built with `cc`
//! into a shared object and loaded with `dlopen`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_texgrad3d_v3d_host
//! ```
#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-v3d",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]
/* the trampolines take the C functions' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::{v3d_refused_draws, yakogl_backend_v3d};
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/// Every log line the library wrote since the last take.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log_take() -> Vec<String> {
    core::mem::take(&mut *LOG.lock().unwrap_or_else(|e| e.into_inner()))
}

fn log_peek() -> Vec<String> {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// The V3D job builder, frame and texture layout code with the Mesa tiling
/// it includes, as a shared object of this test's own (RTLD_LOCAL).
fn lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_texgrad3d_v3d_host");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_job-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object */
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args(["driver/src/v3d/v3d_job.c", "driver/src/v3d/v3d_frame.c", "driver/src/v3d/v3d_tex.c"])
            .args(["driver/src/v3d/v3d_tiling_mesa.c", "-lm", "-o"])
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "the V3D job, frame and layout code builds");
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the job builder loads");
        let _ = std::fs::remove_file(&so);
        h as usize
    }) as *mut c_void
}

fn sym(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a handle `lib` made and a NUL-terminated name.
    let p = unsafe { dlsym(lib(), c.as_ptr()) };
    assert!(!p.is_null(), "{name} in the V3D C code");
    p
}

/// The trampolines: the library's `extern "C"` texture and frame functions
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

    trampoline!(v3d_frame_tiling(width: u32, height: u32, t: *mut V3dTiling));
    trampoline!(v3d_frame_tiling_rts(width: u32, height: u32, rts: u32, t: *mut V3dTiling));
    trampoline!(v3d_frame_tiling_ms(width: u32, height: u32, rts: u32, msaa: bool, t: *mut V3dTiling));
    trampoline!(v3d_frame_tiling_bpp(width: u32, height: u32, rts: u32, msaa: bool, max_bpp: u32,
                                     t: *mut V3dTiling));
    trampoline!(v3d_frame_alloc_sizes(t: *const V3dTiling, draws: u32, page_size: u32, tile_alloc: *mut u32,
                                      tile_state: *mut u32));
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
    LOG.lock().unwrap_or_else(|e| e.into_inner()).push(s);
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

/* ---- the job builder: the real one, observed ---- */

#[derive(Default)]
struct Seen {
    /// Status of every `v3d_job_draw`.
    draws: Vec<i32>,
    /// Draws of every job ended.
    drawn: Vec<u32>,
    /// `v3d_job_begin` / `v3d_job_end` answers that were false.
    failed: u32,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen { draws: Vec::new(), drawn: Vec::new(), failed: 0 });

fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

fn real<T: Copy>(name: &str) -> T {
    let p = sym(name);
    // SAFETY: `T` is the function pointer type of that C function (src/v3d/ffi.rs).
    unsafe { core::mem::transmute_copy(&p) }
}

#[no_mangle]
unsafe extern "C" fn v3d_job_begin(
    j: *mut V3dJob,
    t: *const V3dJobTarget,
    bcl: *mut V3dCl,
    rcl: *mut V3dCl,
    ind: *mut V3dCl,
) -> bool {
    let f: unsafe extern "C" fn(*mut V3dJob, *const V3dJobTarget, *mut V3dCl, *mut V3dCl, *mut V3dCl) -> bool =
        real("v3d_job_begin");
    // SAFETY: the backend's live job, target and lists, passed on.
    let ok = unsafe { f(j, t, bcl, rcl, ind) };
    seen(|s| s.failed += !ok as u32);
    ok
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, layout: *mut c_void) -> i32 {
    let f: unsafe extern "C" fn(*mut V3dJob, *const V3dJobDraw, *mut c_void) -> i32 = real("v3d_job_draw");
    // SAFETY: the backend's live job and draw, passed on.
    let rc = unsafe { f(j, d, layout) };
    seen(|s| s.draws.push(rc));
    rc
}

#[no_mangle]
unsafe extern "C" fn v3d_job_end(
    j: *mut V3dJob,
    c: *const V3dJobClear,
    tile_list_start: *mut u32,
    tile_list_end: *mut u32,
) -> bool {
    let f: unsafe extern "C" fn(*mut V3dJob, *const V3dJobClear, *mut u32, *mut u32) -> bool = real("v3d_job_end");
    // SAFETY: the backend's live job, passed on; read before the call.
    let (ok, drew) = unsafe {
        let drew = (*j).draws;
        (f(j, c, tile_list_start, tile_list_end), drew)
    };
    seen(|s| {
        s.drawn.push(drew);
        s.failed += !ok as u32;
    });
    ok
}

/* ---- the context ---- */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context and back end of the file; the tests take turns and each
/// starts with no error pending, nothing recorded and the log empty.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", log_take());
            assert!(!context::gl_context_create(32, 32).is_null(), "{:?}", log_take());
        }
    });
    // SAFETY: plain GL calls on the one context.
    unsafe {
        glUseProgram(0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    log_take();
    seen(|s| *s = Seen::default());
    g
}

/* ---- the 32 cases ---- */

/// The look-up, as dEQP writes it, with `{c}` the coordinate and `{x}` / `{y}`
/// the gradients (tests/es3_texfunc_v3d.rs's `CASES`, the 3D gradient rows).
const GRAD: &str = "textureGrad(u_sampler, {c}, {x}, {y})";
const PROJ_GRAD: &str = "textureProjGrad(u_sampler, {c}, {x}, {y})";

/// One case: its name after `dEQP-GLES3.functional.shaders.texture_functions.`,
/// the sampler type, the coordinate's type and the look-up.
type Case = (&'static str, &'static str, &'static str, &'static str);

/// The 32 rows of docs/es3/host-gles3-notpass.tsv at 26d1c4a2 that the
/// owners rule `texture(proj)?grad(offset)?\.[iu]?sampler3d_` matches.
#[rustfmt::skip]
static CASES: [Case; 32] = [
    ("texturegrad.isampler3d_fragment", "isampler3D", "vec3", GRAD),
    ("texturegrad.isampler3d_vertex", "isampler3D", "vec3", GRAD),
    ("texturegrad.sampler3d_fixed_fragment", "sampler3D", "vec3", GRAD),
    ("texturegrad.sampler3d_fixed_vertex", "sampler3D", "vec3", GRAD),
    ("texturegrad.sampler3d_float_fragment", "sampler3D", "vec3", GRAD),
    ("texturegrad.sampler3d_float_vertex", "sampler3D", "vec3", GRAD),
    ("texturegrad.usampler3d_fragment", "usampler3D", "vec3", GRAD),
    ("texturegrad.usampler3d_vertex", "usampler3D", "vec3", GRAD),
    ("texturegradoffset.isampler3d_fragment", "isampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("texturegradoffset.isampler3d_vertex", "isampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("texturegradoffset.sampler3d_fixed_fragment", "sampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("texturegradoffset.sampler3d_fixed_vertex", "sampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("texturegradoffset.sampler3d_float_fragment", "sampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    ("texturegradoffset.sampler3d_float_vertex", "sampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
    ("texturegradoffset.usampler3d_fragment", "usampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    ("texturegradoffset.usampler3d_vertex", "usampler3D", "vec3", "textureGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
    ("textureprojgrad.isampler3d_fragment", "isampler3D", "vec4", PROJ_GRAD),
    ("textureprojgrad.isampler3d_vertex", "isampler3D", "vec4", PROJ_GRAD),
    ("textureprojgrad.sampler3d_fixed_fragment", "sampler3D", "vec4", PROJ_GRAD),
    ("textureprojgrad.sampler3d_fixed_vertex", "sampler3D", "vec4", PROJ_GRAD),
    ("textureprojgrad.sampler3d_float_fragment", "sampler3D", "vec4", PROJ_GRAD),
    ("textureprojgrad.sampler3d_float_vertex", "sampler3D", "vec4", PROJ_GRAD),
    ("textureprojgrad.usampler3d_fragment", "usampler3D", "vec4", PROJ_GRAD),
    ("textureprojgrad.usampler3d_vertex", "usampler3D", "vec4", PROJ_GRAD),
    ("textureprojgradoffset.isampler3d_fragment", "isampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("textureprojgradoffset.isampler3d_vertex", "isampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("textureprojgradoffset.sampler3d_fixed_fragment", "sampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("textureprojgradoffset.sampler3d_fixed_vertex", "sampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(-8, 7, 3))"),
    ("textureprojgradoffset.sampler3d_float_fragment", "sampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    ("textureprojgradoffset.sampler3d_float_vertex", "sampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
    ("textureprojgradoffset.usampler3d_fragment", "usampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(3, -8, 7))"),
    ("textureprojgradoffset.usampler3d_vertex", "usampler3D", "vec4", "textureProjGradOffset(u_sampler, {c}, {x}, {y}, ivec3(7, 3, -8))"),
];

/// dEQP's vertex and fragment sources of a gradient case
/// (`ShaderTextureFunctionCase::initShaderSources`, the gradient branch of
/// tests/es3_texfunc_v3d.rs's `sources`): highp coordinate, vec3 gradients.
fn sources(&(name, sampler, ct, expr): &Case) -> (String, String) {
    let vtx = name.ends_with("_vertex");
    let names: [(&str, &str); 3] = if vtx {
        [("{c}", "a_in0"), ("{x}", "a_in1"), ("{y}", "a_in2")]
    } else {
        [("{c}", "v_texCoord"), ("{x}", "v_gradX"), ("{y}", "v_gradY")]
    };
    let call = names.iter().fold(expr.to_string(), |s, (k, n)| s.replace(k, n));
    let mut v = format!("#version 300 es\nin highp vec4 a_position;\nin highp {ct} a_in0;\n");
    v += "in highp vec3 a_in1;\nin highp vec3 a_in2;\n";
    let mut f = String::from("#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n");
    if vtx {
        v += "out mediump vec4 v_color;\n";
        f += "in mediump vec4 v_color;\n";
    } else {
        v += &format!("out highp {ct} v_texCoord;\nout highp vec3 v_gradX;\nout highp vec3 v_gradY;\n");
        f += &format!("in highp {ct} v_texCoord;\nin highp vec3 v_gradX;\nin highp vec3 v_gradY;\n");
    }
    let uniforms =
        format!("uniform highp {sampler} u_sampler;\nuniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n");
    let op = format!("vec4({call})*u_scale + u_bias;\n");
    if vtx {
        v += &uniforms;
    } else {
        f += &uniforms;
    }
    v += "\nvoid main()\n{\n\tgl_Position = a_position;\n";
    f += "\nvoid main()\n{\n";
    if vtx {
        v += &format!("\tv_color = {op}");
        f += "\to_color = v_color;\n";
    } else {
        f += &format!("\to_color = {op}");
        v += "\tv_texCoord = a_in0;\n\tv_gradX = a_in1;\n\tv_gradY = a_in2;\n";
    }
    v += "}\n";
    f += "}\n";
    (v, f)
}

/// The 3D texture of a case's sampler, as dEQP's fixed, float, int and uint
/// cases make it: (internal format, format, type, bytes a texel, min filter).
fn texture_format(name: &str, sampler: &str) -> (GLenum, GLenum, GLenum, usize, GLenum) {
    match sampler {
        "isampler3D" => (GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, 4, GL_NEAREST_MIPMAP_NEAREST),
        "usampler3D" => (GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, 4, GL_NEAREST_MIPMAP_NEAREST),
        _ if name.contains("_float_") => (GL_RGBA16F, GL_RGBA, GL_FLOAT, 16, GL_LINEAR_MIPMAP_NEAREST),
        _ => (GL_RGBA8, GL_RGBA, GL_UNSIGNED_BYTE, 4, GL_LINEAR_MIPMAP_NEAREST),
    }
}

/// The side of the 3D texture; every level down to 1x1x1 is given.
const SIDE: i32 = 16;
/// The side of the colour target.
const TARGET: i32 = 16;

/// The error flag, drained: the first error since the last call.
fn err() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
}

fn shader(what: &str, ty: GLenum, text: &str) -> GLuint {
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{what}: {text:?} did not compile: {:?}", log_take());
        s
    }
}

/// A complete mipmapped `SIDE`^3 texture of the case's kind, bound to unit 0.
fn texture_3d(name: &str, sampler: &str) -> GLuint {
    let (internal, format, ty, cpp, min) = texture_format(name, sampler);
    let bytes = vec![0x40u8; (SIDE * SIDE * SIDE) as usize * cpp];
    let mut t = 0;
    // SAFETY: plain GL calls; `bytes` holds level 0 and so every smaller level.
    unsafe {
        glActiveTexture(GL_TEXTURE0);
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_3D, t);
        let (mut level, mut side) = (0, SIDE);
        loop {
            glTexImage3D(
                GL_TEXTURE_3D,
                level,
                internal as GLint,
                side,
                side,
                side,
                0,
                format,
                ty,
                bytes.as_ptr() as *const c_void,
            );
            if side == 1 {
                break;
            }
            side /= 2;
            level += 1;
        }
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MIN_FILTER, min as GLint);
        let mag = if min == GL_NEAREST_MIPMAP_NEAREST { GL_NEAREST } else { GL_LINEAR };
        glTexParameteri(GL_TEXTURE_3D, GL_TEXTURE_MAG_FILTER, mag as GLint);
        for wrap in [GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T, GL_TEXTURE_WRAP_R] {
            glTexParameteri(GL_TEXTURE_3D, wrap, GL_CLAMP_TO_EDGE as GLint);
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "{name}: the 3D texture: {:?}", log_peek());
    t
}

/// The case's program built through the GL API, drawn once over a
/// `TARGET`-square RGBA8 framebuffer object with its 3D texture bound:
/// no GL error, no refusal, one job draw the real job builder took.
fn build_and_draw(case: &Case) {
    let name = case.0;
    let (vs, fs) = sources(case);
    /* the quad's four vertices: position, coordinate (w 1.0 for the
     * projected forms), and the two gradients */
    static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    static COORD: [f32; 16] = [-0.2, -0.4, 0.1, 1.0, 1.5, -0.4, 0.5, 1.0, -0.2, 2.3, 0.7, 1.0, 1.5, 2.3, 0.9, 1.0];
    static DX: [f32; 12] = [0.01, 0.0, 0.0, 0.05, 0.0, 0.0, 0.02, 0.0, 0.0, 0.1, 0.0, 0.0];
    static DY: [f32; 12] = [0.0, 0.01, 0.005, 0.0, 0.05, 0.01, 0.0, 0.02, 0.02, 0.0, 0.1, 0.05];
    let coord_lanes = if case.2 == "vec4" { 4 } else { 3 };
    let (v, f) = (shader(name, GL_VERTEX_SHADER, &vs), shader(name, GL_FRAGMENT_SHADER, &fs));
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls; the vertex arrays are static, the names made here.
    let (p, t) = unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        for (i, a) in [c"a_position", c"a_in0", c"a_in1", c"a_in2"].iter().enumerate() {
            glBindAttribLocation(p, i as GLuint, a.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{name}: link: {:?}", log_take());
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"u_sampler".as_ptr()), 0);
        glUniform4f(glGetUniformLocation(p, c"u_scale".as_ptr()), 1.0, 1.0, 1.0, 1.0);
        glUniform4f(glGetUniformLocation(p, c"u_bias".as_ptr()), 0.0, 0.0, 0.0, 0.0);
        assert_eq!(err(), GL_NO_ERROR, "{name}: the program and its uniforms: {:?}", log_peek());

        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, TARGET, TARGET);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{name}");
        glViewport(0, 0, TARGET, TARGET);

        let t = texture_3d(name, case.1);

        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 16, POS.as_ptr() as *const c_void);
        glVertexAttribPointer(1, coord_lanes, GL_FLOAT, 0, 16, COORD.as_ptr() as *const c_void);
        glVertexAttribPointer(2, 3, GL_FLOAT, 0, 12, DX.as_ptr() as *const c_void);
        glVertexAttribPointer(3, 3, GL_FLOAT, 0, 12, DY.as_ptr() as *const c_void);
        for i in 0..4 {
            glEnableVertexAttribArray(i);
        }
        assert_eq!(err(), GL_NO_ERROR, "{name}: the target and the vertex state: {:?}", log_peek());
        (p, t)
    };
    let base = v3d_refused_draws();
    log_take();
    seen(|s| *s = Seen::default());
    // SAFETY: plain GL calls; the vertex data is static.
    unsafe {
        glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        glFinish();
    }
    let log = log_peek();
    assert_eq!(err(), GL_NO_ERROR, "{name}: the draw raised a GL error: {log:?}");
    assert_eq!(v3d_refused_draws(), base, "{name}: the back end refused the draw: {log:?}");
    assert!(!log.iter().any(|l| l.contains("refused") || l.contains("not recorded")), "{name}: {log:?}");
    let (draws, drawn, failed) = seen(|s| (s.draws.clone(), s.drawn.clone(), s.failed));
    assert_eq!(failed, 0, "{name}: the job builder said no: {log:?}");
    assert_eq!(draws, [V3D_JOB_OK], "{name}: one job draw, taken (no -ENOTSUP, no -EINVAL): {log:?}");
    assert_eq!(drawn, [1], "{name}: one job, holding the draw");
    // SAFETY: plain GL calls on names made here.
    unsafe {
        for i in 0..4 {
            glDisableVertexAttribArray(i);
        }
        glUseProgram(0);
        glDeleteProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
        glDeleteTextures(1, &t);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(1, &rb);
    }
    assert_eq!(err(), GL_NO_ERROR, "{name}: the clean-up");
}

/// The 32 programs are dEQP's: the coordinate and gradient types and the
/// look-up of each name, and both stages of each look-up.
#[test]
fn the_table_is_the_32_rows() {
    let mut forms = BTreeMap::<&str, usize>::new();
    for &(name, sampler, ct, expr) in &CASES {
        let (group, rest) = name.split_once('.').expect("group.case");
        *forms.entry(group).or_default() += 1;
        assert_eq!(sampler.to_ascii_lowercase(), rest.split('_').next().unwrap(), "{name}");
        assert_eq!(ct == "vec4", group.starts_with("textureproj"), "{name}: the projected forms take a vec4");
        assert_eq!(expr.contains("Offset"), group.ends_with("offset"), "{name}");
        assert_eq!(expr.contains("Proj"), group.starts_with("textureproj"), "{name}");
    }
    let want = [("texturegrad", 8), ("texturegradoffset", 8), ("textureprojgrad", 8), ("textureprojgradoffset", 8)];
    assert_eq!(forms.into_iter().collect::<Vec<_>>(), want);
}

/// Every one of the 32 builds and its draw is admitted, GL_NO_ERROR.
#[test]
fn every_3d_gradient_look_up_builds_and_draws_without_an_error() {
    let _g = rig();
    for case in &CASES {
        build_and_draw(case);
    }
}
