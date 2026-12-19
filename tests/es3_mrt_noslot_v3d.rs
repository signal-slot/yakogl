// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A colour output with no attachment slot on the V3D 4.2 (noslot-fix):
//! through the real GL core and the real V3D back end, the job builder
//! stood in for (the rig of tests/es3_v3d_refusal_gl.rs, with the jobs'
//! targets and each draw's fragment code and uniform stream recorded).
//!
//! ES 3.0 4.2.1 drops the write of a fragment output that no draw buffer
//! names. The back end refused such a draw ("a colour output with no
//! attachment slot", A10 of docs/notes/v3d-refusals.md); it now draws it
//! with the program's variant that leaves those outputs out (the `drop`
//! key of src/v3d/backend.rs `f32_rt_program`, the compiler's `rt_drop`,
//! Mesa's `fs_key->cbufs`). The job keeps the framebuffer's RT count; the
//! variant's code writes the TLB only for the attached RTs.
//!
//! Each test checks the draw raises no GL error and logs no refusal, the job
//! configures the attached RTs only, the fragment code's TLB writes are two
//! f16 words for each attached RT and none past them, and the TLB config
//! words of the attached RTs 1.. are in the stream and none past them (the
//! config of RT 0's f16 vec4 is the one the compiler leaves out). The same
//! program drawn with a slot for every output writes them all (the plain
//! program), the revert check of the variant.
//!
//! The four-output case is gl_test case 245 part 5 pair (a): the
//! four-output program over RGBA16F, RGBA8 and RGBA8, with four draw buffers
//! reported (`backend::HOST_DRAW_TARGETS` = 4, as the board runs it with the
//! knob).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_mrt_noslot_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_mrt_noslot");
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
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the module.
        unsafe {
            /* four draw buffers, as gl_test case 245 runs with the knob:
             * what DRAW_TARGETS = 4 would report (src/core/backend.rs) */
            yakogl::backend::HOST_DRAW_TARGETS.store(4, core::sync::atomic::Ordering::Relaxed);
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

const W: GLsizei = 24;
const H: GLsizei = 16;

const VS: &str = "#version 300 es\nin vec4 p;\nvoid main() { gl_Position = p; }\n";
/// Two outputs, locations 0 and 1.
const FS2: &str = "#version 300 es\nprecision mediump float;\nlayout(location = 0) out vec4 c;\n\
                   layout(location = 1) out vec4 d;\n\
                   void main() { c = vec4(0.25, 0.5, 0.75, 1.0); d = vec4(1.0); }\n";
/// gl_test case 245's four-output program: a colour per location 0..3
/// (driver/tools/pvrlab/gl_test_es3_mrt4.inc).
const FS4: &str = "#version 300 es\nprecision mediump float;\n\
                   layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
                   layout(location = 2) out vec4 o2;\nlayout(location = 3) out vec4 o3;\n\
                   void main() { o0 = vec4(1.0, 0.0, 0.0, 1.0); o1 = vec4(0.0, 1.0, 0.0, 1.0);\n\
                   o2 = vec4(0.0, 0.0, 1.0, 1.0); o3 = vec4(1.0, 1.0, 0.0, 1.0); }\n";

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

/// Make `fs` (with `VS`) the current program.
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
        assert_eq!(ok, 1, "{:?}", log_lines());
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

/// A framebuffer of renderbuffers of each format in `formats`, as colour
/// attachments 0.., current, every one a draw buffer, with the viewport on it.
fn fbo(formats: &[GLenum]) -> GLuint {
    let mut fb = 0;
    // SAFETY: plain GL calls with room for one name each.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        for (i, f) in formats.iter().enumerate() {
            let mut rb = 0;
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, *f, W, H);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rb);
        }
        let list: Vec<GLenum> = (0..formats.len() as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
        glDrawBuffers(list.len() as GLsizei, list.as_ptr());
        glViewport(0, 0, W, H);
    }
    assert_eq!(err(), GL_NO_ERROR, "the framebuffer is legal state: {:?}", log_lines());
    // SAFETY: plain GL call.
    assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE, "{:?}", log_lines());
    fb
}

/// Draw `fs` into a framebuffer of `formats` and hand back the one job and
/// its one draw, after checking the draw raised no GL error and the back end
/// logged no refusal.
fn draw_into(fs: &str, formats: &[GLenum]) -> (Job, Draw) {
    let fb = fbo(formats);
    program(fs);
    draw_triangle();
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    assert_eq!(err(), GL_NO_ERROR, "{formats:x?}: {:?}", log_lines());
    let refused: Vec<_> = log_lines().into_iter().filter(|l| l.contains("refus")).collect();
    assert!(refused.is_empty(), "{formats:x?}: {refused:?}");
    let drawn: Vec<Job> = jobs().into_iter().filter(|j| !j.draws.is_empty()).collect();
    assert_eq!(drawn.len(), 1, "one job draws: {:?}", jobs());
    assert_eq!(drawn[0].draws.len(), 1, "{:?}", drawn[0]);
    let d = drawn[0].draws[0].clone();
    (drawn[0].clone(), d)
}

/// The draw writes RT 0..`written` and nothing past them: two f16 words a
/// vec4 RT (TLB_VEC_SIZE_4_F16, select.rs), the config of each RT 1.. in the
/// stream (RT 0's f16 vec4 config is the default the compiler leaves out)
/// and none of RT `written`..3.
fn writes_only(d: &Draw, written: u32, what: &str) {
    assert_eq!(d.tlb_writes, 2 * written as usize, "{what}: two f16 words for each of RT 0..{written}: {d:x?}");
    for rt in 1..written {
        assert!(d.constants.contains(&tlb_config_f16(rt, 4)), "{what}: RT {rt} written: {d:x?}");
    }
    for rt in written..4 {
        assert!(!d.constants.contains(&tlb_config_f16(rt, 4)), "{what}: nothing for RT {rt}: {d:x?}");
    }
}

/* ---- the tests ---- */

/// gl_test case 245 part 5 pair (a): the four-output program into RGBA16F +
/// RGBA8 + RGBA8. Drawn with no GL error and no refusal; the job configures
/// the three attachments (RT 1 and 2 at their memory), and the program
/// writes RT 0..2 and nothing for output 3, which has no slot. Revert check:
/// with the refusal back the draw raises GL_INVALID_OPERATION; with the
/// plain program the code writes RT 3 too (8 TLB words).
#[test]
fn four_outputs_into_three_attachments_write_the_three() {
    let _g = rig();
    let (job, d) = draw_into(FS4, &[GL_RGBA16F, GL_RGBA8, GL_RGBA8]);
    assert_eq!(job.rts, 3, "the framebuffer's three RTs, none added for output 3: {job:x?}");
    assert!(job.rt[0] != 0 && job.rt[1] != 0, "RT 1 and RT 2 are attachments 1 and 2: {job:x?}");
    assert_eq!(job.rt[2], 0, "no RT 3: {job:x?}");
    writes_only(&d, 3, "four outputs, three attachments");
}

/// A two-output program into one attachment: drawn with no GL error and no
/// refusal, one RT configured, and output 1 left out (RT 0's two f16 words
/// alone). Revert check: as above.
#[test]
fn two_outputs_into_one_attachment_write_the_one() {
    let _g = rig();
    let (job, d) = draw_into(FS2, &[GL_RGBA8]);
    assert!(job.rts <= 1, "RT 0 alone: {job:x?}");
    assert_eq!(job.rt, [0; 3], "{job:x?}");
    writes_only(&d, 1, "two outputs, one attachment");
}

/// The same programs with a slot for every output are the plain programs:
/// every output written (the variant is only for the draws above).
#[test]
fn with_a_slot_for_every_output_every_output_is_written() {
    let _g = rig();
    let (job, d) = draw_into(FS4, &[GL_RGBA16F, GL_RGBA8, GL_RGBA8, GL_RGBA8]);
    assert_eq!(job.rts, 4, "{job:x?}");
    writes_only(&d, 4, "four outputs, four attachments");
    rig_reset();
    let (job, d) = draw_into(FS2, &[GL_RGBA8, GL_RGBA8]);
    assert_eq!(job.rts, 2, "{job:x?}");
    writes_only(&d, 2, "two outputs, two attachments");
}

/// The draws after the variant's first find it: two draws of the
/// four-output program into three attachments are one job of two draws,
/// each writing RT 0..2 only.
#[test]
fn the_variant_is_kept_for_the_draws_after_it() {
    let _g = rig();
    let fb = fbo(&[GL_RGBA16F, GL_RGBA8, GL_RGBA8]);
    program(FS4);
    draw_triangle();
    draw_triangle();
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
    }
    assert_eq!(err(), GL_NO_ERROR, "{:?}", log_lines());
    let drawn: Vec<Job> = jobs().into_iter().filter(|j| !j.draws.is_empty()).collect();
    assert_eq!(drawn.len(), 1, "{drawn:x?}");
    assert_eq!(drawn[0].draws.len(), 2, "{drawn:x?}");
    for d in &drawn[0].draws {
        writes_only(d, 3, "a draw after the first");
    }
}

/// Forget what the earlier draws of a test recorded.
fn rig_reset() {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    JOBS.lock().unwrap_or_else(|e| e.into_inner()).clear();
}
