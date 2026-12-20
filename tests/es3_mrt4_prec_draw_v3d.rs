// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The four-target draw of dEQP's builtin-function precision matrix shapes on
//! V3D 4.2 (rc14-mat4-draw-test, plan #505, cause RC14, family
//! RC14-builtin-mat4-output-draw-buffers): through the real GL core and the
//! real V3D back end, the job builder stood in for (the rig of
//! tests/es3_mrt4_fragout_random_v3d.rs), under the four-target knob
//! `v3d_debug_set_draw_targets(4)` the board runs with.
//!
//! tests/es3_builtin_prec_v3d.rs only links the 54 programs with four draw
//! targets. This file draws the output shapes the mat4 cases write: a mat4's
//! four columns, one column an output (a `vec4` array, four `vec4`s, four
//! `uvec4`s or four `uvec2`s) into four attachments of the formats dEQP
//! uses for them (RGBA8, RGBA32UI, RG32UI), and a mix of the three. The
//! fragment shader computes a `mat4` from constants and writes each column
//! to its output; what is pinned is the code's shape and the job, not the
//! values (the board's and the simulator's).
//!
//! Per shape the draw is checked to: raise no GL error and log no refusal;
//! make one job of four render targets, RT 1..3 at their own memory, whose
//! `rt_format` is Mesa's output image format of each attachment and whose
//! internal type and bpp (`state::rt_format`) are the ones Mesa gives that
//! format (RGBA8: type 8 at 32 bpp, RG32UI: 32UI at 64, RGBA32UI: 32UI at
//! 128); and write the TLB as `vir_emit_tlb_color_write`
//! (nir_to_vir.c:1953-2035) does for each of the four outputs: a float
//! output is two f16 words (config `tlb_config_f16`, left out for RT 0 with
//! four components), an integer output one 32-bit word a component (config
//! `tlb_config_32b`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_mrt4_prec_draw_v3d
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
use yakogl::v3d::state;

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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_mrt4_prec_draw");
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

/* ---- the mat4 output shapes ---- */

/// The tile-buffer row Mesa gives an attachment format (v3dx_format_table.c):
/// (V3D_OUTPUT_IMAGE_FORMAT_*, internal type, internal bpp), written out
/// here and compared with `state::rt_format`.
fn mesa_row(gl: GLenum) -> (u32, u32, u32) {
    match gl {
        GL_RGBA8 => (V3D_OUTPUT_IMAGE_FORMAT_RGBA8, V3D_INTERNAL_TYPE_8, V3D_INTERNAL_BPP_32),
        GL_RG32UI => (V3D_OUTPUT_IMAGE_FORMAT_RG32UI, V3D_INTERNAL_TYPE_32UI, V3D_INTERNAL_BPP_64),
        GL_RGBA32UI => (V3D_OUTPUT_IMAGE_FORMAT_RGBA32UI, V3D_INTERNAL_TYPE_32UI, V3D_INTERNAL_BPP_128),
        _ => panic!("no Mesa row for {gl:#x} in this table"),
    }
}

fn surf(gl: GLenum) -> u8 {
    use yakogl::backend::{GLES_SURF_RG32UI, GLES_SURF_RGBA32UI, GLES_SURF_RGBA8888};
    match gl {
        GL_RGBA8 => GLES_SURF_RGBA8888,
        GL_RG32UI => GLES_SURF_RG32UI,
        GL_RGBA32UI => GLES_SURF_RGBA32UI,
        _ => unreachable!(),
    }
}

/// The matrix of the shader: `m` from constants, each column written to its
/// output as `col` says (`$` is the column's index).
const MAT: &str = "\tmat4 m = mat4(0.125, 0.25, 0.375, 0.5, 0.5, 0.375, 0.25, 0.125, \
                   0.0625, 0.1875, 0.3125, 0.4375, 0.9, 0.8, 0.7, 0.6);\n\
                   \tm = matrixCompMult(m, transpose(m));\n";

/// A fragment shader of four outputs at locations 0..3, one column each.
/// `decl`: the declarations; `col`: the assignment of column i (`@` is i).
fn fs(decl: &str, col: &str) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    s += decl;
    s += "void main()\n{\n";
    s += MAT;
    for i in 0..4 {
        s += &col.replace('@', &i.to_string());
    }
    s + "}\n"
}

/// Per output: (float output, components), in location order.
type Shape = [(bool, u32); 4];

const F4: Shape = [(false, 4); 4];
const U4: Shape = [(true, 4); 4];
const U2: Shape = [(true, 2); 4];

/// Draw `fs` into four attachments of `formats` and check the job and the
/// TLB writes against Mesa's, `shape` being the four outputs.
fn check(what: &str, fs: &str, formats: [GLenum; 4], shape: Shape) {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let (fb, rbs) = fbo(&formats);
    program(fs);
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

    /* the four render targets, each at its Mesa row */
    assert_eq!(job.rts, 4, "{what}: the job keeps the four render targets: {job:?}");
    for rt in 1..4 {
        assert_ne!(job.rt[rt - 1], 0, "{what}: RT {rt} is at its own memory: {job:?}");
    }
    for (rt, &f) in formats.iter().enumerate() {
        let (output, ty, bpp) = mesa_row(f);
        let row = state::rt_format(surf(f)).unwrap_or_else(|| panic!("{what}: RT {rt}: {f:#x} has no row"));
        assert_eq!(
            (row.output, row.internal_type, row.internal_bpp),
            (output, ty, bpp),
            "{what}: RT {rt}: output format, internal type and bpp of {f:#x}"
        );
        if job.typed {
            assert_eq!(job.rt_format[rt], output, "{what}: RT {rt}'s output image format: {job:?}");
        } else {
            assert_eq!(output, V3D_OUTPUT_IMAGE_FORMAT_RGBA8, "{what}: RT {rt}: an untyped job is RGBA8: {job:?}");
        }
    }

    /* the TLB writes of all four outputs */
    let (mut words, mut configs) = (0usize, Vec::new());
    for (rt, &(int, comps)) in shape.iter().enumerate() {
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
    assert_eq!(draw.tlb_writes, words, "{what}: TLB words for RT 0..4: {draw:x?}");
    for c in &configs {
        assert!(draw.constants.contains(c), "{what}: config {c:#x} is in the stream: {draw:x?}");
    }
}

/// A `vec4` array, a column to an element: four RGBA8 attachments.
#[test]
fn a_vec4_array_of_columns_draws_into_four_rgba8() {
    let _g = rig();
    let fs = fs("layout(location = 0) out mediump vec4 o[4];\n", "\to[@] = m[@];\n");
    check("vec4 o[4]", &fs, [GL_RGBA8; 4], F4);
}

/// Four `vec4` outputs, a column each: four RGBA8 attachments.
#[test]
fn four_vec4_outputs_draw_into_four_rgba8() {
    let _g = rig();
    let decl: String = (0..4).map(|i| format!("layout(location = {i}) out mediump vec4 o{i};\n")).collect();
    let fs = fs(&decl, "\to@ = m[@];\n");
    check("vec4 o0..o3", &fs, [GL_RGBA8; 4], F4);
}

/// Four `uvec4` outputs, a column's bits each: four RGBA32UI attachments.
#[test]
fn four_uvec4_outputs_draw_into_four_rgba32ui() {
    let _g = rig();
    let decl: String = (0..4).map(|i| format!("layout(location = {i}) out highp uvec4 o{i};\n")).collect();
    let fs = fs(&decl, "\to@ = floatBitsToUint(m[@]);\n");
    check("uvec4 o0..o3", &fs, [GL_RGBA32UI; 4], U4);
}

/// Four `uvec2` outputs, half a column's bits each: four RG32UI attachments.
#[test]
fn four_uvec2_outputs_draw_into_four_rg32ui() {
    let _g = rig();
    let decl: String = (0..4).map(|i| format!("layout(location = {i}) out highp uvec2 o{i};\n")).collect();
    let fs = fs(&decl, "\to@ = floatBitsToUint(m[@].xy);\n");
    check("uvec2 o0..o3", &fs, [GL_RG32UI; 4], U2);
}

/// The three formats at once: RGBA8, RGBA32UI, RG32UI, RGBA8, the largest
/// bpp (128) at RT 1 and not at RT 0.
#[test]
fn rgba8_rgba32ui_and_rg32ui_draw_together() {
    let _g = rig();
    let decl = "layout(location = 0) out mediump vec4 o0;\n\
                layout(location = 1) out highp uvec4 o1;\n\
                layout(location = 2) out highp uvec2 o2;\n\
                layout(location = 3) out mediump vec4 o3;\n";
    let col = "\to0 = m[0];\n\to1 = floatBitsToUint(m[1]);\n\to2 = floatBitsToUint(m[2].xy);\n\to3 = m[3];\n";
    let fs = fs(decl, "");
    let fs = fs.replace("}\n", &format!("{col}}}\n"));
    check("mixed", &fs, [GL_RGBA8, GL_RGBA32UI, GL_RG32UI, GL_RGBA8], [(false, 4), (true, 4), (true, 2), (false, 4)]);
}
