// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3.functional.fragment_out.random seeds on the V3D 4.2 with four
//! draw targets (rc14-fragout-seeds-test, plan #505, cause RC14): through the
//! real GL core and the real V3D back end, the job builder stood in for (the
//! rig of tests/es3_mrt_noslot_v3d.rs), under the four-target knob
//! `v3d_debug_set_draw_targets(4)` the board runs with.
//!
//! Each seed's colour attachment formats and fragment outputs (type,
//! precision, location, array length) are the ones `createRandomCase`
//! (modules/gles3/functional/es3fFragmentOutputTests.cpp, `de::Random` of
//! framework/delibs/debase/deRandom.c, VK-GL-CTS at 93bca01) generates for
//! the seed, replayed offline and written out as the literal table `SEEDS`
//! below. The seeds are the 26 that investigation rc14-fragout-random-cause
//! expects to pass with four targets once a colour output with no
//! attachment slot is dropped (noslot-fix). Every one of them has four
//! targets (`numTargets` = 4), so none has an output without a slot of its
//! own; `outputs_without_a_slot_are_dropped` adds that case by drawing the
//! shapes of seeds 8, 33 and 66 into three attachments, which is not a dEQP
//! case.
//!
//! One deviation from dEQP: the fragment shader assigns constants to the
//! outputs, where dEQP copies varyings fed by vertex attributes. The test
//! pins the code's shape (TLB writes and configs) and the job's targets,
//! not the values; values are the board's and the simulator's.
//!
//! Per seed the draw is checked to: raise no GL error and log no refusal;
//! make one job of four render targets whose `rt_format` is Mesa's output
//! image format of each attachment (`state::rt_format`, v3dx_format_table.c)
//! when the job is typed (RGBA8 on all four otherwise) with RT 1..3 at their
//! own memory; and write the TLB as Mesa's `vir_emit_tlb_color_write`
//! (nir_to_vir.c:1953-2035) does for each location: a float output is f16
//! words (two for three or four components, one for fewer, the config
//! `tlb_config_f16`, left out for RT 0 with three or four components), an
//! integer output is one 32-bit word a component (the config
//! `tlb_config_32b`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_mrt4_fragout_random_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs
#![cfg(all(
    feature = "shaderc-online",
    feature = "gpu-v3d",
    feature = "host-test",
    feature = "test-knobs",
    not(feature = "report-es2")
))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::shaderc::online::v3d::decode::decode as qpu_decode;
use yakogl::shaderc::online::v3d::isa::{AddOp, Instr, MulOp};
use yakogl::shaderc::online::v3d::select::tlb_config_f16;
use yakogl::v3d::backend::yakogl_backend_v3d;
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- the job builder: records, draws nothing ---- */

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log_lines() -> Vec<String> {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// One draw as the job builder was handed it: the fragment program's
/// constant uniforms (the TLB config words among them) and its TLB writes.
#[derive(Clone, Debug)]
struct Draw {
    constants: Vec<u32>,
    tlb_writes: usize,
}

/// One job: the render targets it configures (`V3dJobTarget::rts`, 0 and
/// 1 both RT 0 alone), RT 1..3's addresses (0: none) and its draws.
#[derive(Clone, Debug)]
struct Job {
    rts: u32,
    rt: [u32; 3],
    /// `V3dJobTarget::typed` and `rt_format`: the output image format of each RT.
    typed: bool,
    rt_format: [u32; 4],
    draws: Vec<Draw>,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());

fn jobs() -> Vec<Job> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).push(Job {
        rts: t.rts,
        rt: t.rt.map(|r| r.address),
        typed: t.typed,
        rt_format: t.rt_format,
        draws: Vec::new(),
    });
    t.width != 0 && t.height != 0
}

/// The TLB and TLBU writes of the fragment code at `gpu` (to the end of its
/// allocation: the words past the program are zeros or do not decode).
fn tlb_writes_at(gpu: u32) -> usize {
    const WADDR_TLB: u8 = 7;
    const WADDR_TLBU: u8 = 8;
    let code: Vec<u64> = with_platform(|p| match p.allocs.range(..=u64::from(gpu)).next_back() {
        Some((base, a)) if u64::from(gpu) < base + a.size as u64 => {
            let from = (u64::from(gpu) - base) as usize / 8;
            a.mem[from..a.size / 8].to_vec()
        }
        _ => panic!("the fragment code at {gpu:#x} is in no allocation"),
    });
    let mut n = 0;
    for w in code {
        if let Ok(Instr::Alu(a)) = qpu_decode(w) {
            for (waddr, magic, writes) in
                [(a.add.waddr, a.add.magic, a.add.op != AddOp::Nop), (a.mul.waddr, a.mul.magic, a.mul.op != MulOp::Nop)]
            {
                if magic && writes && (waddr == WADDR_TLB || waddr == WADDR_TLBU) {
                    n += 1;
                }
            }
        }
    }
    n
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job and a draw whose pointers live for the call.
    let (j, d) = unsafe { (&mut *j, &*d) };
    j.draws += 1;
    // SAFETY: the job's BCL is live.
    unsafe { (*j.bcl).used += 120 };
    // SAFETY: the draw's fragment program and its stream, as long as it says.
    let (code, constants) = unsafe {
        let fs = &*d.fs;
        let stream = if fs.uniforms.is_null() || fs.num_uniforms == 0 {
            &[][..]
        } else {
            core::slice::from_raw_parts(fs.uniforms, fs.num_uniforms as usize)
        };
        (fs.code, stream.iter().filter(|u| u.contents == 0).map(|u| u.data).collect::<Vec<_>>())
    };
    let draw = Draw { constants, tlb_writes: tlb_writes_at(code) };
    if let Some(job) = JOBS.lock().unwrap_or_else(|e| e.into_inner()).last_mut() {
        job.draws.push(draw);
    }
    V3D_JOB_OK
}

#[no_mangle]
unsafe extern "C" fn v3d_job_end(
    j: *mut V3dJob,
    _c: *const V3dJobClear,
    _tile_list_start: *mut u32,
    _tile_list_end: *mut u32,
) -> bool {
    // SAFETY: the backend passes its live job; its lists are live.
    unsafe {
        (*(*j).bcl).used += 1;
        (*(*j).rcl).used = 200;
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_mrt4_fragout_random");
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

/* ---- the context ---- */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context and back end of the module; the tests take turns and
/// each starts with nothing recorded and nothing pending.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    /* four draw buffers, as the board runs them with the knob */
    yakogl::v3d::debug::v3d_debug_set_draw_targets(4);
    assert_eq!(yakogl::backend::draw_targets(), 4);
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
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    g
}

/* ---- helpers ---- */

use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::shaderc::online::v3d::select::tlb_config_32b;

const W: GLsizei = 24;
const H: GLsizei = 16;

const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";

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
    let c = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile");
        s
    }
}

fn program(fs: &str) {
    let (v, f) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{fs:?}: {:?}", log_lines());
        glUseProgram(p);
    }
}

fn draw_triangle() {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
}

/// A framebuffer of one renderbuffer per entry of `formats`, as colour
/// attachments 0.., current, every one a draw buffer, the viewport on it.
fn fbo(formats: &[GLenum]) -> (GLuint, Vec<GLuint>) {
    let (mut fb, mut rbs) = (0, Vec::new());
    // SAFETY: plain GL calls with room for one name each.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, f) in formats.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, W, H);
            assert_eq!(err(), GL_NO_ERROR, "storage {f:#x}");
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
            rbs.push(rb);
        }
        let list: Vec<GLenum> = (0..formats.len() as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
        glDrawBuffers(list.len() as GLsizei, list.as_ptr());
        glViewport(0, 0, W, H);
    }
    assert_eq!(err(), GL_NO_ERROR, "the framebuffer is legal state: {:?}", log_lines());
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE, "{formats:x?}");
    (fb, rbs)
}

/* ---- dEQP's random cases, as literal tables ---- */

/// One fragment output: (GLSL type, precision, location, array length: 0 for
/// no array), `FragmentOutput` of es3fFragmentOutputTests.cpp.
type Out = (&'static str, &'static str, u32, u32);

/// (seed, outputs, the format of colour attachments 0..3), `createRandomCase`.
#[rustfmt::skip]
const SEEDS: &[(u32, &[Out], [GLenum; 4])] = &[
    (0, &[("uvec4", "mediump", 0, 0), ("ivec4", "lowp", 1, 2), ("vec4", "lowp", 3, 1)], [GL_R32UI, GL_RGBA32I, GL_RGBA8I, GL_RGB10_A2]),
    (8, &[("uvec4", "highp", 0, 0), ("ivec3", "lowp", 1, 0), ("uvec3", "highp", 2, 0), ("uvec2", "lowp", 3, 0)], [GL_RGBA16UI, GL_R32I, GL_RGB10_A2UI, GL_R8UI]),
    (17, &[("ivec3", "mediump", 0, 0), ("vec3", "lowp", 1, 0), ("uvec4", "lowp", 2, 0), ("uvec4", "lowp", 3, 0)], [GL_R16I, GL_SRGB8_ALPHA8, GL_RG32UI, GL_RGBA8UI]),
    (21, &[("ivec4", "mediump", 0, 2), ("ivec2", "highp", 2, 2)], [GL_RG8I, GL_RG32I, GL_RG16I, GL_RG16I]),
    (24, &[("vec4", "lowp", 0, 0), ("uint", "lowp", 1, 0), ("ivec4", "highp", 2, 0), ("uvec2", "highp", 3, 1)], [GL_RGBA4, GL_R8UI, GL_RG16I, GL_RG16UI]),
    (25, &[("ivec2", "lowp", 0, 3), ("uvec4", "mediump", 3, 0)], [GL_RGBA16I, GL_RG8I, GL_R32I, GL_R8UI]),
    (29, &[("uint", "lowp", 0, 4)], [GL_R16UI, GL_RGBA32UI, GL_RG32UI, GL_RGBA16UI]),
    (33, &[("float", "lowp", 0, 0), ("uvec3", "mediump", 1, 1), ("vec4", "highp", 2, 0), ("uvec2", "mediump", 3, 0)], [GL_RGB8, GL_RG16UI, GL_RGB5_A1, GL_RGBA16UI]),
    (41, &[("uvec2", "highp", 0, 0), ("uvec4", "lowp", 1, 0), ("ivec3", "highp", 2, 0), ("int", "lowp", 3, 0)], [GL_RG8UI, GL_RGBA8UI, GL_RGBA16I, GL_R32I]),
    (45, &[("uint", "highp", 0, 0), ("uint", "highp", 1, 0), ("uint", "mediump", 2, 2)], [GL_RG32UI, GL_R16UI, GL_RGBA16UI, GL_RG8UI]),
    (55, &[("vec3", "lowp", 0, 0), ("ivec4", "highp", 1, 0), ("ivec4", "highp", 2, 1), ("ivec4", "lowp", 3, 0)], [GL_RGBA4, GL_RG16I, GL_R8I, GL_RGBA32I]),
    (56, &[("uint", "lowp", 0, 3), ("ivec2", "lowp", 3, 0)], [GL_RGBA8UI, GL_RG8UI, GL_RG8UI, GL_RG32I]),
    (66, &[("vec4", "lowp", 0, 0), ("uvec3", "mediump", 1, 2), ("ivec3", "lowp", 3, 0)], [GL_RGB8, GL_RG32UI, GL_R16UI, GL_RG32I]),
    (67, &[("vec4", "mediump", 0, 0), ("uvec3", "mediump", 1, 2), ("ivec3", "lowp", 3, 1)], [GL_SRGB8_ALPHA8, GL_RG16UI, GL_RGB10_A2UI, GL_R16I]),
    (70, &[("uvec2", "lowp", 0, 0), ("uvec4", "highp", 1, 0), ("vec4", "highp", 2, 0), ("vec2", "lowp", 3, 1)], [GL_RGBA8UI, GL_R16UI, GL_RGB5_A1, GL_RGB10_A2]),
    (71, &[("vec3", "lowp", 0, 0), ("ivec4", "highp", 1, 0), ("vec3", "mediump", 2, 0), ("vec4", "mediump", 3, 1)], [GL_RG16F, GL_RGBA16I, GL_RG16F, GL_R16F]),
    (72, &[("ivec2", "lowp", 0, 0), ("ivec4", "lowp", 1, 3)], [GL_RG16I, GL_RGBA16I, GL_RG32I, GL_R16I]),
    (75, &[("int", "lowp", 0, 3), ("uvec3", "lowp", 3, 0)], [GL_RGBA32I, GL_RG32I, GL_RG8I, GL_RG32UI]),
    (78, &[("uint", "lowp", 0, 0), ("vec2", "mediump", 1, 2), ("uvec2", "lowp", 3, 0)], [GL_RGBA16UI, GL_RG8, GL_RGB8, GL_RG8UI]),
    (79, &[("uint", "lowp", 0, 1), ("uvec3", "lowp", 1, 0), ("float", "highp", 2, 0), ("ivec2", "highp", 3, 1)], [GL_RG32UI, GL_RGB10_A2UI, GL_RGBA16F, GL_RG16I]),
    (82, &[("uvec3", "mediump", 0, 0), ("vec2", "lowp", 1, 3)], [GL_R32UI, GL_R8, GL_RGB10_A2, GL_RGBA16F]),
    (86, &[("vec2", "mediump", 0, 0), ("vec3", "lowp", 1, 0), ("ivec2", "highp", 2, 0), ("ivec2", "mediump", 3, 0)], [GL_RGB5_A1, GL_SRGB8_ALPHA8, GL_RG32I, GL_R16I]),
    (88, &[("vec2", "mediump", 0, 0), ("ivec3", "highp", 1, 3)], [GL_RGBA4, GL_R8I, GL_RGBA16I, GL_RG32I]),
    (90, &[("int", "highp", 0, 0), ("uvec2", "highp", 1, 0), ("ivec3", "mediump", 2, 1), ("ivec3", "lowp", 3, 0)], [GL_R16I, GL_RGBA32UI, GL_R16I, GL_RGBA16I]),
    (94, &[("vec3", "lowp", 0, 0), ("int", "lowp", 1, 2), ("vec3", "lowp", 3, 0)], [GL_RGBA8, GL_R32I, GL_R8I, GL_RGBA8]),
    (96, &[("int", "mediump", 0, 0), ("vec3", "lowp", 1, 0), ("uvec3", "highp", 2, 0), ("vec3", "mediump", 3, 0)], [GL_R8I, GL_RGB565, GL_RGB10_A2UI, GL_SRGB8_ALPHA8]),
];

/// `V3D_OUTPUT_IMAGE_FORMAT_*` of an attachment format as Mesa's format table
/// has it (v3dx_format_table.c): every format of eight bits a channel or
/// fewer is the RGBA8 surface, the half-float names share RGBA16F.
fn mesa_output(gl: GLenum) -> u32 {
    match gl {
        GL_RGBA4 | GL_RGB5_A1 | GL_RGB8 | GL_RGB565 | GL_RG8 | GL_R8 | GL_RGBA8 => V3D_OUTPUT_IMAGE_FORMAT_RGBA8,
        GL_SRGB8_ALPHA8 => V3D_OUTPUT_IMAGE_FORMAT_SRGB8_ALPHA8,
        GL_RGB10_A2 => V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2,
        GL_RGB10_A2UI => V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2UI,
        GL_RG16F | GL_RGBA16F => V3D_OUTPUT_IMAGE_FORMAT_RGBA16F,
        GL_R16F => V3D_OUTPUT_IMAGE_FORMAT_R16F,
        GL_R8I => V3D_OUTPUT_IMAGE_FORMAT_R8I,
        GL_R8UI => V3D_OUTPUT_IMAGE_FORMAT_R8UI,
        GL_R16I => V3D_OUTPUT_IMAGE_FORMAT_R16I,
        GL_R16UI => V3D_OUTPUT_IMAGE_FORMAT_R16UI,
        GL_R32I => V3D_OUTPUT_IMAGE_FORMAT_R32I,
        GL_R32UI => V3D_OUTPUT_IMAGE_FORMAT_R32UI,
        GL_RG8I => V3D_OUTPUT_IMAGE_FORMAT_RG8I,
        GL_RG8UI => V3D_OUTPUT_IMAGE_FORMAT_RG8UI,
        GL_RG16I => V3D_OUTPUT_IMAGE_FORMAT_RG16I,
        GL_RG16UI => V3D_OUTPUT_IMAGE_FORMAT_RG16UI,
        GL_RG32I => V3D_OUTPUT_IMAGE_FORMAT_RG32I,
        GL_RG32UI => V3D_OUTPUT_IMAGE_FORMAT_RG32UI,
        GL_RGBA8I => V3D_OUTPUT_IMAGE_FORMAT_RGBA8I,
        GL_RGBA8UI => V3D_OUTPUT_IMAGE_FORMAT_RGBA8UI,
        GL_RGBA16I => V3D_OUTPUT_IMAGE_FORMAT_RGBA16I,
        GL_RGBA16UI => V3D_OUTPUT_IMAGE_FORMAT_RGBA16UI,
        GL_RGBA32I => V3D_OUTPUT_IMAGE_FORMAT_RGBA32I,
        GL_RGBA32UI => V3D_OUTPUT_IMAGE_FORMAT_RGBA32UI,
        _ => panic!("no Mesa row for {gl:#x} in this table"),
    }
}

/// Component class and count of a GLSL type name: (integer output, components).
fn shape(ty: &str) -> (bool, u32) {
    let comps = match ty.chars().last() {
        Some(c @ '2'..='4') => c.to_digit(10).unwrap(),
        _ => 1,
    };
    (ty.starts_with('i') || ty.starts_with('u'), comps)
}

/// A constant of the type, to assign to an output.
fn value(ty: &str) -> String {
    let (int, n) = shape(ty);
    let lit: Vec<String> = (0..n)
        .map(|i| match (ty.starts_with('u'), int) {
            (true, _) => format!("{}u", i + 1),
            (false, true) => format!("{}", i as i32 - 1),
            _ => format!("{:?}", (i + 1) as f32 / 8.0),
        })
        .collect();
    if n == 1 {
        lit[0].clone()
    } else {
        format!("{ty}({})", lit.join(", "))
    }
}

/// dEQP's fragment shader for the outputs (`createProgram`): an output with
/// an array length is declared as an array at its location, assigned
/// element by element.
fn fragment_shader(outs: &[Out]) -> String {
    let mut fs = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    let mut body = String::new();
    for (n, &(ty, prec, loc, arr)) in outs.iter().enumerate() {
        if arr > 0 {
            fs += &format!("layout(location = {loc}) out {prec} {ty} out{n}[{arr}];\n");
            for e in 0..arr {
                body += &format!("\tout{n}[{e}] = {};\n", value(ty));
            }
        } else {
            fs += &format!("layout(location = {loc}) out {prec} {ty} out{n};\n");
            body += &format!("\tout{n} = {};\n", value(ty));
        }
    }
    fs + "void main()\n{\n" + &body + "}\n"
}

/// The type of the output at each location, dEQP's `outTypes`.
fn per_location(outs: &[Out]) -> Vec<&'static str> {
    let mut v = Vec::new();
    for &(ty, _, loc, arr) in outs {
        assert_eq!(v.len() as u32, loc, "the outputs are contiguous");
        v.extend(std::iter::repeat_n(ty, arr.max(1) as usize));
    }
    v
}

/// Draw `outs` into attachments of `formats` and check the draw against
/// Mesa: `formats.len()` render targets, a TLB write for each output that
/// has a slot, and none for the ones that have not.
fn check(what: &str, outs: &[Out], formats: &[GLenum]) {
    let locs = per_location(outs);
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let (fb, rbs) = fbo(formats);
    program(&fragment_shader(outs));
    draw_triangle();
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(rbs.len() as GLsizei, rbs.as_ptr());
    }
    assert_eq!(err(), GL_NO_ERROR, "{what}: the draw is accepted: {:?}", log_lines());
    let refused: Vec<_> = log_lines().into_iter().filter(|l| l.contains("refus")).collect();
    assert!(refused.is_empty(), "{what}: {refused:?}");
    let drawn: Vec<Job> = jobs().into_iter().filter(|j| !j.draws.is_empty()).collect();
    assert_eq!(drawn.len(), 1, "{what}: one job draws: {:?}", jobs());
    let (job, draw) = (&drawn[0], &drawn[0].draws[0]);
    assert_eq!(drawn[0].draws.len(), 1, "{what}: {job:?}");

    /* the render targets and their types */
    let n = formats.len();
    assert_eq!(job.rts as usize, n, "{what}: the job keeps the framebuffer's {n} render targets: {job:?}");
    for rt in 1..n {
        assert_ne!(job.rt[rt - 1], 0, "{what}: RT {rt} is at its own memory: {job:?}");
    }
    let want: Vec<u32> = formats.iter().map(|&f| mesa_output(f)).collect();
    if job.typed {
        assert_eq!(&job.rt_format[..n], &want[..], "{what}: output image formats of RT 0..{n}: {job:?}");
    } else {
        assert!(
            want.iter().all(|&o| o == V3D_OUTPUT_IMAGE_FORMAT_RGBA8),
            "{what}: an untyped job is RGBA8 only: {want:?}"
        );
    }

    /* the TLB writes */
    let (mut words, mut configs) = (0usize, Vec::new());
    for (rt, ty) in locs.iter().enumerate().take(n) {
        let (int, comps) = shape(ty);
        let rt = rt as u32;
        if int {
            words += comps as usize;
            configs.push(tlb_config_32b(rt, comps));
        } else {
            words += if comps >= 3 { 2 } else { 1 };
            if rt != 0 || comps < 3 {
                configs.push(tlb_config_f16(rt, comps));
            }
        }
    }
    assert_eq!(draw.tlb_writes, words, "{what}: TLB words for RT 0..{n}: {draw:x?}");
    for c in &configs {
        assert!(draw.constants.contains(c), "{what}: config {c:#x} is in the stream: {draw:x?}");
    }
    for (rt, ty) in locs.iter().enumerate().skip(n) {
        let (_, comps) = shape(ty);
        for c in [tlb_config_f16(rt as u32, comps), tlb_config_32b(rt as u32, comps)] {
            assert!(!draw.constants.contains(&c), "{what}: nothing for RT {rt} (no slot): {c:#x} in {draw:x?}");
        }
    }
}

fn seed(s: u32) {
    let _g = rig();
    let &(_, outs, formats) = SEEDS.iter().find(|r| r.0 == s).expect("a seed of the table");
    check(&format!("seed {s}"), outs, &formats);
}

macro_rules! seeds {
    ($($name:ident = $s:expr),* $(,)?) => { $( #[test] fn $name() { seed($s); } )* };
}

seeds!(
    seed_0 = 0,
    seed_8 = 8,
    seed_17 = 17,
    seed_21 = 21,
    seed_24 = 24,
    seed_25 = 25,
    seed_29 = 29,
    seed_33 = 33,
    seed_41 = 41,
    seed_45 = 45,
    seed_55 = 55,
    seed_56 = 56,
    seed_66 = 66,
    seed_67 = 67,
    seed_70 = 70,
    seed_71 = 71,
    seed_72 = 72,
    seed_75 = 75,
    seed_78 = 78,
    seed_79 = 79,
    seed_82 = 82,
    seed_86 = 86,
    seed_88 = 88,
    seed_90 = 90,
    seed_94 = 94,
    seed_96 = 96,
);

/// The shapes of seeds 8, 33 and 66 into three attachments: the output at
/// location 3 has no slot and is dropped (noslot-fix), not refused.
#[test]
fn outputs_without_a_slot_are_dropped() {
    let _g = rig();
    for s in [8, 33, 66] {
        let &(_, outs, f) = SEEDS.iter().find(|r| r.0 == s).unwrap();
        assert!(per_location(outs).len() == 4);
        check(&format!("seed {s}'s outputs, 3 attachments"), outs, &f[..3]);
    }
}

/// Every seed of the table is a four-target case with all four locations
/// written, and the table covers the mix the item asks for.
#[test]
fn the_table_covers_four_targets_and_mixed_classes() {
    let (mut float, mut int, mut uint, mut mixed, mut arrays) = (0, 0, 0, 0, 0);
    for &(s, outs, _) in SEEDS {
        let locs = per_location(outs);
        assert_eq!(locs.len(), 4, "seed {s}: four targets");
        let classes: Vec<u8> = locs
            .iter()
            .map(|t| {
                if t.starts_with('u') {
                    2
                } else if t.contains("int") {
                    1
                } else {
                    0
                }
            })
            .collect();
        float += classes.contains(&0) as u32;
        int += classes.contains(&1) as u32;
        uint += classes.contains(&2) as u32;
        mixed += (classes.iter().any(|&c| c != classes[0])) as u32;
        arrays += outs.iter().any(|o| o.3 > 0) as u32;
    }
    assert!(float > 0 && int > 0 && uint > 0 && arrays > 0, "{float} {int} {uint} {arrays}");
    assert!(mixed >= 6, "mixed float/int/uint seeds: {mixed}");
}
