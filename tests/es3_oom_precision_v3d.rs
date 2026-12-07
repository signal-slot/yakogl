// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The five GL_OUT_OF_MEMORY draws of the Pi 4's dEQP-GLES3 run at b1b5b845
//! (plan #428 item fix-oom-precision), as dEQP issues them, through the GL
//! API, the real GL core and the real V3D back end. HOST-ONLY.
//!
//! `dEQP-GLES3.functional.shaders.builtin_functions.precision.{abs,cosh,
//! fract,mix,sub}.highp_fragment.scalar` (images S03, S04, S05, S06, S08)
//! ended ResourceError, "Error in draw: glGetError() returned
//! GL_OUT_OF_MEMORY at glsShaderExecUtil.cpp:684"; each console
//! (tools/cts/log/2026-11-pi4-gles3-b1b5b845-rows16-30/S0N.console.txt) names
//! the refusal before it: "draw refused: a target larger than the tile memory
//! is sized for (2048x2048), or empty", `glDrawArrays was not recorded
//! (-22)`. No allocation ran out: dEQP's FragmentOutExecutor
//! (glsShaderExecUtil.cpp, `execute`) sizes its framebuffer
//! min(GL_MAX_RENDERBUFFER_SIZE, numValues) wide, and the GL core reports
//! 4096 while the back end's tile memory was sized for 2048; the refusal was
//! -EINVAL, which `submit_draw` (src/gl/draw.rs) raises as GL_OUT_OF_MEMORY.
//! The precision cases draw 16,384 random inputs plus their fixed ones, so
//! the target is 4096 x 5 of R32F (EXT_color_buffer_float, which the V3D
//! reports) or R32UI (floatBitsToUint outputs, without it), and the draw is
//! that many GL_POINTS from client arrays, one point a pixel.
//!
//! Fixed by commit 6d2e7d0d (plan #376 item fix-v3d, issue #1261,
//! docs/notes/v3d-large-targets.md), after b1b5b845: `MAX_TARGET` is 4096.
//! This file pins it for the five cases' own draw shape (their shaders, input
//! counts, formats and target size): each draw raises no GL error, is not
//! refused, runs as one job of the whole 4096 x 5 target that stays inside
//! its renderbuffer, and reads back as dEQP reads it.
//! tests/es3_large_target_v3d.rs keeps the limit itself (RGBA8 targets, the
//! refusal past 4096). Host dEQP (tools/cts/host-deqp-run.sh --gpu=v3d
//! --module=gles3) at f85f4551 gives the five cases no ResourceError.
//!
//! The job builder and the GPU are stood in for as in
//! tests/es3_large_target_v3d.rs: at job end RT 0 is filled with `DRAW`'s
//! four bytes when the job drew, inside the job's target, never past the
//! allocation (an overrun is recorded).
//!
//! Run it with the feature set below (R32UI, no GL_EXT_color_buffer_float);
//! with `color-buffer-float` added the same draws are R32F and pass too.
//! With `MAX_TARGET` set back to 2048 every case fails (the draw refused).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_oom_precision_v3d
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", feature = "host-test", not(feature = "report-es2")))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]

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
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::{v3d_refused_draws, yakogl_backend_v3d};
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- the job builder and the GPU: records, fills the raster store ---- */

#[derive(Default)]
struct Seen {
    jobs: Vec<V3dJobTarget>,
    log: Vec<String>,
    /// Raster stores the stand-in GPU would have written past their allocation.
    overruns: u32,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen { jobs: Vec::new(), log: Vec::new(), overruns: 0 });

fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

fn log_lines() -> Vec<String> {
    seen(|s| s.log.clone())
}

/// What the stand-in GPU stores in every pixel a job drew (32 bits a pixel,
/// as R32F and R32UI are): 0x3f408040, a plain float as R32F.
const DRAW: [u8; 4] = [0x40, 0x80, 0x40, 0x3F];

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
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, _d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job.
    unsafe {
        (*j).draws += 1;
        (*(*j).bcl).used += 120;
    }
    V3D_JOB_OK
}

/// `w` x `h` pixels of `px` at `addr`, `stride` bytes a row, inside the
/// platform allocation that holds `addr`.
fn fill(addr: u32, stride: u32, w: u32, h: u32, px: [u8; 4]) {
    if addr == 0 || w == 0 || h == 0 {
        return;
    }
    let ok = with_platform(|p| match p.allocs.range_mut(..=addr as u64).next_back() {
        Some((base, a)) => {
            let off = (addr as u64 - base) as usize;
            let last = off + (h as usize - 1) * stride as usize + w as usize * 4;
            if last > a.size {
                return false;
            }
            // SAFETY: the allocation is `size` bytes of u64s and `last` is inside it.
            let bytes = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
            for y in 0..h as usize {
                for x in 0..w as usize {
                    let o = off + y * stride as usize + x * 4;
                    bytes[o..o + 4].copy_from_slice(&px);
                }
            }
            true
        }
        None => true,
    });
    if !ok {
        seen(|s| s.overruns += 1);
    }
}

#[no_mangle]
unsafe extern "C" fn v3d_job_end(
    j: *mut V3dJob,
    c: *const V3dJobClear,
    _tile_list_start: *mut u32,
    _tile_list_end: *mut u32,
) -> bool {
    // SAFETY: the backend passes its live job and clear; its lists are live.
    let (t, c, drew) = unsafe {
        (*(*j).bcl).used += 1;
        (*(*j).rcl).used = 200;
        ((*j).t, *c, (*j).draws > 0)
    };
    /* 32 bits a pixel, RT 0 only (this file's targets) */
    if !c.load_rt0 {
        fill(t.address, t.stride, t.width, t.height, c.rgba8.to_le_bytes());
    }
    if drew {
        fill(t.address, t.stride, t.width, t.height, DRAW);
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

/// The tile-size table of v3d_frame.c, as the backend's unit tests fake it.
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
unsafe extern "C" fn v3d_frame_alloc_sizes(t: *const V3dTiling, _d: u32, _page: u32, ta: *mut u32, ts: *mut u32) {
    // SAFETY: the backend's parameters.
    unsafe {
        let n = (*t).tiles_x * (*t).tiles_y;
        *ta = n * 128 + 8192;
        *ts = n * 256;
    }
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_oom_precision_v3d");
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

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context and back end of the module; the tests take turns and
/// each starts with nothing recorded and nothing pending.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the module.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", log_lines());
            assert!(!context::gl_context_create(32, 32).is_null(), "{:?}", log_lines());
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    seen(|s| *s = Seen::default());
    g
}

/* ---- dEQP's executor, as glsShaderExecUtil.cpp builds it ---- */

/// The error flag, drained: the first error since the last call.
fn err() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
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

/// One of the five cases: its function, its scalar inputs and the
/// statement dEQP's generated shader computes `out0` with.
struct Case {
    name: &'static str,
    inputs: &'static [&'static str],
    body: &'static str,
}

const CASES: [Case; 5] = [
    Case { name: "abs", inputs: &["in0"], body: "out0 = abs(in0);" },
    Case { name: "cosh", inputs: &["in0"], body: "out0 = cosh(in0);" },
    Case { name: "fract", inputs: &["in0"], body: "out0 = fract(in0);" },
    Case { name: "mix", inputs: &["in0", "in1", "in2"], body: "out0 = mix(in0, in1, in2);" },
    Case { name: "sub", inputs: &["in0", "in1"], body: "out0 = in0 - in1;" },
];

/// The case's program, the executor's shape: a_position and one flat highp
/// float varying per input, point size 1, `out0` in location 0, as a float
/// (`int_outputs` false: R32F) or through floatBitsToUint (true: R32UI).
/// Attribute 0 is a_position, input `i` attribute `i + 1`.
fn program(c: &Case, int_outputs: bool) -> GLuint {
    let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut fs = String::from("#version 300 es\n");
    for i in c.inputs {
        vs += &format!("in highp float a_{i};\nflat out highp float vtx_out_{i};\n");
        fs += &format!("flat in highp float vtx_out_{i};\n");
    }
    vs += "void main (void)\n{\n    gl_Position = a_position;\n    gl_PointSize = 1.0;\n";
    for i in c.inputs {
        vs += &format!("    vtx_out_{i} = a_{i};\n");
    }
    vs += "}\n";
    let out_ty = if int_outputs { "uint" } else { "float" };
    fs += &format!("layout(location = 0) out highp {out_ty} o_out0;\nvoid main (void)\n{{\n");
    for i in c.inputs {
        fs += &format!("    highp float {i} = vtx_out_{i};\n");
    }
    fs += &format!("    highp float out0;\n    {}\n", c.body);
    fs += if int_outputs { "    o_out0 = floatBitsToUint(out0);\n}\n" } else { "    o_out0 = out0;\n}\n" };
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
    // SAFETY: plain GL calls; NUL-terminated names that live for the calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        for (n, i) in c.inputs.iter().enumerate() {
            let name = CString::new(format!("a_{i}")).unwrap();
            glBindAttribLocation(p, n as GLuint + 1, name.as_ptr());
        }
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{}: link", c.name);
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// The precision cases' input count: 16,384 random inputs (glsBuiltinPrecisionTests.cpp
/// `defRandoms`) plus the fixed ones; any count past 4 x 4096 makes the
/// same 4096 x 5 target.
const NUM_VALUES: usize = 16384 + 16;

/// What one draw did.
#[derive(Debug, PartialEq)]
struct Outcome {
    error: GLenum,
    refused: u32,
    jobs: Vec<(u32, u32)>,
    overruns: u32,
}

/// FragmentOutExecutor::execute for `c`: the framebuffer
/// min(GL_MAX_RENDERBUFFER_SIZE, n) x the rows `n` needs of R32F or R32UI,
/// glDrawBuffers, the viewport on it, `n` GL_POINTS from client arrays, one
/// a pixel; then the read-back dEQP does. (The outcome, the target size, the
/// read-back's red channel.)
fn execute(c: &Case, int_outputs: bool, n: usize) -> (Outcome, (u32, u32), Vec<u32>) {
    let prog = program(c, int_outputs);
    let mut max_rb: GLint = 0;
    // SAFETY: a plain query with a live out pointer.
    unsafe { glGetIntegerv(GL_MAX_RENDERBUFFER_SIZE, &mut max_rb) };
    let w = (max_rb as usize).min(n);
    let h = n.div_ceil(w);
    let positions: Vec<f32> = (0..n)
        .flat_map(|i| {
            let (ix, iy) = (i % w, i / w);
            [-1.0 + 2.0 * ((ix as f32 + 0.5) / w as f32), -1.0 + 2.0 * ((iy as f32 + 0.5) / h as f32)]
        })
        .collect();
    let inputs: Vec<Vec<f32>> =
        (0..c.inputs.len()).map(|k| (0..n).map(|i| (i as f32 - 8192.0) / (97.0 + k as f32)).collect()).collect();
    let fmt = if int_outputs { GL_R32UI } else { GL_R32F };
    let (mut fb, mut rb) = (0, 0);
    seen(|s| *s = Seen::default());
    let base = v3d_refused_draws();
    // SAFETY: plain GL calls; the client arrays outlive the draw, which
    // glFinish completes before they are dropped.
    let error = unsafe {
        glGenFramebuffers(1, &mut fb);
        glGenRenderbuffers(1, &mut rb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, fmt, w as GLsizei, h as GLsizei);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        assert_eq!(err(), GL_NO_ERROR, "{}: framebuffer set-up", c.name);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{}", c.name);
        let bufs = [GL_COLOR_ATTACHMENT0];
        glDrawBuffers(1, bufs.as_ptr());
        glViewport(0, 0, w as GLsizei, h as GLsizei);
        glUseProgram(prog);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, positions.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        for (k, v) in inputs.iter().enumerate() {
            glVertexAttribPointer(k as GLuint + 1, 1, GL_FLOAT, 0, 0, v.as_ptr() as *const c_void);
            glEnableVertexAttribArray(k as GLuint + 1);
        }
        glDrawArrays(GL_POINTS, 0, n as GLsizei);
        let e = err();
        glFinish();
        for k in 0..=c.inputs.len() {
            glDisableVertexAttribArray(k as GLuint);
        }
        e
    };
    let refused = v3d_refused_draws().wrapping_sub(base);
    let (jobs, overruns) = seen(|s| (s.jobs.iter().map(|t| (t.width, t.height)).collect(), s.overruns));
    /* dEQP reads RGBA of the format's type (glsShaderExecUtil.cpp) */
    let mut px = vec![0xEEEE_EEEEu32; w * h * 4];
    // SAFETY: plain GL calls; `px` holds w x h RGBA pixels of 32-bit channels.
    let red = unsafe {
        let (format, ty) = if int_outputs { (GL_RGBA_INTEGER, GL_UNSIGNED_INT) } else { (GL_RGBA, GL_FLOAT) };
        glReadPixels(0, 0, w as GLsizei, h as GLsizei, format, ty, px.as_mut_ptr() as *mut c_void);
        assert_eq!(err(), GL_NO_ERROR, "{}: glReadPixels", c.name);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(1, &rb);
        glUseProgram(0);
        glDeleteProgram(prog);
        px.chunks(4).map(|p| p[0]).collect()
    };
    (Outcome { error, refused, jobs, overruns }, (w as u32, h as u32), red)
}

/// Each of the five cases' draws, R32F or R32UI as dEQP picks: no GL error (it was
/// GL_OUT_OF_MEMORY at b1b5b845), nothing refused, one job of the whole
/// 4096 x 5 target inside its renderbuffer, every pixel drawn on read-back.
fn check(c: &Case) {
    let _g = rig();
    let drawn = u32::from_le_bytes(DRAW);
    /* glsShaderExecUtil.cpp hasFloatRenderTargets: float outputs only where
     * GL_EXT_color_buffer_float is claimed (the `color-buffer-float` build) */
    // SAFETY: a plain query; the GL core's NUL-terminated string.
    let exts = unsafe { CStr::from_ptr(glGetString(GL_EXTENSIONS) as *const c_char) }.to_string_lossy().into_owned();
    let int_outputs = !exts.split(' ').any(|e| e == "GL_EXT_color_buffer_float");
    {
        let what = format!("{}.highp_fragment.scalar ({})", c.name, if int_outputs { "R32UI" } else { "R32F" });
        let (o, size, red) = execute(c, int_outputs, NUM_VALUES);
        assert_eq!(size, (4096, 5), "{what}: the executor's target");
        assert_eq!(
            o,
            Outcome { error: GL_NO_ERROR, refused: 0, jobs: vec![(4096, 5)], overruns: 0 },
            "{what}: {:?}",
            log_lines()
        );
        assert!(!log_lines().iter().any(|l| l.contains("draw refused")), "{what}: {:?}", log_lines());
        if let Some(n) = red.iter().position(|&r| r != drawn) {
            panic!("{what}: pixel ({}, {}) read back {:#x}", n % 4096, n / 4096, red[n]);
        }
    }
}

#[test]
fn abs_highp_fragment_scalar_draws() {
    check(&CASES[0]);
}

#[test]
fn cosh_highp_fragment_scalar_draws() {
    check(&CASES[1]);
}

#[test]
fn fract_highp_fragment_scalar_draws() {
    check(&CASES[2]);
}

#[test]
fn mix_highp_fragment_scalar_draws() {
    check(&CASES[3]);
}

#[test]
fn sub_highp_fragment_scalar_draws() {
    check(&CASES[4]);
}
