// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! What the V3D back end hands the job builder for four colour targets, one
//! of them alpha-less (GL_RGB8 or GL_RGB565 at draw buffer 1 or 2), read
//! through the back end's own job capture (`test-knobs`,
//! `yakogl::v3d::backend::v3d_debug_set_job_hook`): each job's target, the
//! back end's record of which RT 1..3 have no alpha (`Target::no_alpha_rt`),
//! each draw's scissor box and per-RT COLOR_WRITE_MASKS, and the
//! `V3dJobClear` the job ends with (clear colours, loads, `force_alpha_1_rt`).
//! Plan #505 (RC14 on V3D 4.2), item clear-quad-rig.
//!
//! What it pins:
//! - the plumbing from `Target::no_alpha_rt` (`GlesDraw::target_alpha_bits_rt`)
//!   to the job's `force_alpha_1_rt`: the alpha-less RT carries it, the RGBA8
//!   RTs and RT 0 do not, an integer RT without alpha does not (Mesa forces
//!   alpha only for a format whose alpha is X, v3dx_rcl.c:99);
//! - the alpha-less load path: a second job that loads the four RTs keeps
//!   `force_alpha_1_rt` on the loaded alpha-less RT;
//! - the scissor box and the per-RT masks of a draw and of a masked,
//!   scissored clear quad reach the job as the GL set them;
//! - the TLB clear colours of a whole glClearBufferfv of each target.
//!
//! The job builder (driver/src/v3d/v3d_job.c) is stood in for as in
//! tests/es3_mrt4_ds_v3d.rs: it draws nothing and records what it is handed,
//! which each test compares with what the capture saw, so the capture is the
//! builder's input. The pixels are the board's (gl_test case 245,
//! docs/notes/mrt4-v3d-pvr.md).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_mrt4_job_capture_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs
#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-v3d",
    not(feature = "gpu-v3d71"),
    not(feature = "report-es2"),
    feature = "test-knobs"
))]
use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::{v3d_debug_set_job_hook, yakogl_backend_v3d, V3dDebugJobEvent};
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- what the capture and the stood-in job builder saw ---- */

/// One job as the back end's capture told it.
#[derive(Clone, Debug)]
struct Job {
    target: V3dJobTarget,
    no_alpha_rt: [bool; 3],
    draws: Vec<V3dJobState>,
    clear: Option<V3dJobClear>,
}

#[derive(Default)]
struct Seen {
    /// The capture's jobs, in order.
    jobs: Vec<Job>,
    /// What the stood-in job builder was handed: targets, draw states, clears.
    builder_targets: Vec<V3dJobTarget>,
    builder_draws: Vec<V3dJobState>,
    builder_clears: Vec<V3dJobClear>,
    log: Vec<String>,
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    jobs: Vec::new(),
    builder_targets: Vec::new(),
    builder_draws: Vec::new(),
    builder_clears: Vec::new(),
    log: Vec::new(),
});

fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The capture's receiver: every event into `SEEN.jobs`.
fn hook(e: &V3dDebugJobEvent) {
    seen(|s| match *e {
        V3dDebugJobEvent::Begin { target, no_alpha_rt } => {
            s.jobs.push(Job { target, no_alpha_rt, draws: Vec::new(), clear: None })
        }
        V3dDebugJobEvent::Draw { state } => s.jobs.last_mut().expect("a draw inside a begun job").draws.push(state),
        V3dDebugJobEvent::End { clear } => {
            let j = s.jobs.last_mut().expect("an end of a begun job");
            assert!(j.clear.is_none(), "one end a job");
            j.clear = Some(clear);
        }
    })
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
    seen(|s| s.builder_targets.push(t));
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job and a draw whose state lives for the call.
    let (j, st) = unsafe { (&mut *j, *(*d).st) };
    j.draws += 1;
    // SAFETY: the job's BCL is live.
    unsafe { (*j.bcl).used += 120 };
    seen(|s| s.builder_draws.push(st));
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
    unsafe {
        seen(|s| s.builder_clears.push(*c));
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_mrt4_job_capture_v3d");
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

/// The one context and back end of the file, with the capture's receiver
/// set; the tests take turns and each starts with nothing recorded.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::v3d::debug::v3d_debug_set_draw_targets(4);
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", seen(|s| s.log.clone()));
            assert!(!context::gl_context_create(32, 32).is_null(), "{:?}", seen(|s| s.log.clone()));
        }
        v3d_debug_set_job_hook(Some(hook));
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    seen(|s| *s = Seen::default());
    g
}

const W: GLsizei = 24;
const H: GLsizei = 16;

/// One framebuffer of `colours` (draw buffers 0..n), `f` run under it,
/// flushed. Returns the capture's jobs; asserts no GL error, no refused draw,
/// and that the capture saw exactly what the job builder was handed.
fn scene(colours: &[GLenum], f: impl FnOnce()) -> Vec<Job> {
    let mut fb = 0;
    let mut rbs = vec![0; colours.len()];
    // SAFETY: plain GL calls with room for the names each writes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(colours.len() as GLsizei, rbs.as_mut_ptr());
        let mut bufs = vec![];
        for (i, &c) in colours.iter().enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, rbs[i]);
            glRenderbufferStorage(GL_RENDERBUFFER, c, W, H);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rbs[i]);
            bufs.push(GL_COLOR_ATTACHMENT0 + i as u32);
        }
        glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
        let log = seen(|s| s.log.clone());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{colours:x?}: {log:?}");
        glViewport(0, 0, W, H);
        while glGetError() != GL_NO_ERROR {}
        seen(|s| *s = Seen::default());
        let before = yakogl::v3d::backend::v3d_refused_draws();
        f();
        glFinish();
        let refused = yakogl::v3d::backend::v3d_refused_draws().wrapping_sub(before);
        let e = glGetError();
        glColorMask(1, 1, 1, 1);
        glDisable(GL_SCISSOR_TEST);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(colours.len() as GLsizei, rbs.as_ptr());
        let s = seen(core::mem::take);
        assert_eq!((e, refused), (GL_NO_ERROR, 0), "{colours:x?}: {:?}", s.log);
        /* the capture is the builder's input, job by job */
        let targets: Vec<V3dJobTarget> = s.jobs.iter().map(|j| j.target).collect();
        let draws: Vec<V3dJobState> = s.jobs.iter().flat_map(|j| j.draws.iter().copied()).collect();
        let clears: Vec<V3dJobClear> = s.jobs.iter().map(|j| j.clear.expect("every captured job was ended")).collect();
        assert_eq!(targets, s.builder_targets, "{colours:x?}: the captured targets are the builder's");
        assert_eq!(draws, s.builder_draws, "{colours:x?}: the captured draws are the builder's");
        assert_eq!(clears, s.builder_clears, "{colours:x?}: the captured clears are the builder's");
        s.jobs
    }
}

fn shader(ty: GLenum, src: &str) -> GLuint {
    let c = CString::new(src).unwrap();
    // SAFETY: plain GL calls; the string lives for the call.
    unsafe {
        let s = glCreateShader(ty);
        let srcs = [c.as_ptr()];
        glShaderSource(s, 1, srcs.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "compile {ty:#x}: {src}\n{:?}", seen(|s| s.log.clone()));
        s
    }
}

/// A draw of one triangle over the whole target by a program with four
/// `vec4` outputs, under the state `f` sets.
fn drawn(f: impl FnOnce()) {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    let mut fs = String::from("#version 300 es\nprecision highp float;\n");
    for i in 0..4 {
        fs += &format!("layout(location = {i}) out vec4 o{i};\n");
    }
    fs += "void main() {\n";
    for i in 0..4 {
        fs += &format!("  o{i} = vec4(0.5, 1.0, 0.2, 0.5);\n");
    }
    fs += "}\n";
    let v =
        shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 a_position;\nvoid main() { gl_Position = a_position; }\n");
    let f_ = shader(GL_FRAGMENT_SHADER, &fs);
    let name = CString::new("a_position").unwrap();
    // SAFETY: plain GL calls on handles just made; TRI is static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f_);
        glBindAttribLocation(p, 0, name.as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link: {:?}", seen(|s| s.log.clone()));
        glUseProgram(p);
        glDeleteShader(v);
        glDeleteShader(f_);
        f();
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glUseProgram(0);
        glDeleteProgram(p);
    }
}

/// The clear colour of draw buffer `n`: none equals another, alpha below 1.
fn colour(n: usize) -> [f32; 4] {
    [(n as f32 + 1.0) * 0.2, 1.0 - n as f32 * 0.25, 0.5, 0.4]
}

/// `colour(n)` as the RGBA8 word the TLB clears with (R in the low byte).
fn word(n: usize) -> u32 {
    let b = colour(n).map(|v| (v * 255.0 + 0.5) as u32);
    b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24
}

/// glClearBufferfv of each of the four draw buffers to its own `colour`.
fn clear_four() {
    for n in 0..4 {
        // SAFETY: a four-element array.
        unsafe { glClearBufferfv(GL_COLOR, n as GLint, colour(n).as_ptr()) };
    }
}

/// RT `rt`'s clear word of a job: RT 0's `rgba8` / `clear_rt[0]`, RT n's
/// `rgba8_rt[n - 1]` / `clear_rt[n]` (a typed job).
fn clear_word(t: &V3dJobTarget, c: &V3dJobClear, rt: usize) -> u32 {
    match (t.typed, rt) {
        (true, n) => c.clear_rt[n][0],
        (false, 0) => c.rgba8,
        (false, n) => c.rgba8_rt[n - 1],
    }
}

/// RT `rt`'s COLOR_WRITE_MASKS nibble of a draw (PIPE_MASK_RGBA, set =
/// written): RT 0 `colormask`, RT 1..3 `rt_colormask` with
/// `rt_colormask_own`, else RT 0's.
fn rt_mask(st: &V3dJobState, rt: usize) -> u32 {
    if rt > 0 && st.rt_colormask_own {
        (st.rt_colormask >> (4 * (rt - 1))) & 0xf
    } else {
        st.colormask & 0xf
    }
}

/// The four formats with `fmt` at draw buffer `at`, RGBA8 elsewhere.
fn formats(fmt: GLenum, at: usize) -> [GLenum; 4] {
    let mut f = [GL_RGBA8; 4];
    f[at] = fmt;
    f
}

/// `force_alpha_1_rt` (and `no_alpha_rt`) of a job whose alpha-less RT is `at`.
fn forced(at: usize) -> [bool; 3] {
    let mut f = [false; 3];
    f[at - 1] = true;
    f
}

const ALPHALESS: [GLenum; 2] = [GL_RGB8, GL_RGB565];

/* ---- force_alpha_1_rt: the clear job and the load job ---------------------- */

/// A whole glClearBufferfv of each of four targets with an alpha-less one at
/// draw buffer 1 or 2, then (another job) a draw of four outputs. The first
/// job is the TLB's clear: nothing loaded, each RGBA8 RT's clear word its
/// own colour, the alpha-less RT marked `no_alpha_rt` by the back end and
/// `force_alpha_1_rt` in the job, RT 0 and the RGBA8 RTs neither. The second
/// job loads all four (the alpha-less load path) and still forces the
/// alpha-less RT's alpha to 1 alone; its draw's COLOR_WRITE_MASKS leave that
/// RT's alpha unwritten and every other channel written.
#[test]
fn the_alphaless_rt_alone_is_forced_in_the_clear_job_and_the_load_job() {
    let _g = rig();
    for fmt in ALPHALESS {
        for at in [1usize, 2] {
            let w = format!("{fmt:#x} at {at}");
            let jobs = scene(&formats(fmt, at), || {
                clear_four();
                // SAFETY: a plain GL call.
                unsafe { glFinish() };
                drawn(|| {});
            });
            assert_eq!(jobs.len(), 2, "{w}: the clear's job and the draw's: {jobs:?}");
            for (n, j) in jobs.iter().enumerate() {
                let c = j.clear.as_ref().unwrap();
                assert_eq!(j.target.rts, 4, "{w}: job {n}: four RTs");
                assert_eq!(j.no_alpha_rt, forced(at), "{w}: job {n}: the back end's alpha-less RT");
                assert_eq!(c.force_alpha_1_rt, forced(at), "{w}: job {n}: force_alpha_1_rt on RT {at} alone");
                assert!(!c.force_alpha_1, "{w}: job {n}: RT 0 is RGBA8, not forced");
            }
            let (t, c) = (&jobs[0].target, jobs[0].clear.as_ref().unwrap());
            assert!(jobs[0].draws.is_empty(), "{w}: the clear is the TLB's, no quad");
            assert!(!c.load_rt0 && c.load_rt.iter().all(|l| !l), "{w}: the clear job loads nothing");
            for rt in (0..4).filter(|&rt| rt != at) {
                assert_eq!(clear_word(t, c, rt), word(rt), "{w}: RT {rt}'s clear colour");
            }
            let c = jobs[1].clear.as_ref().unwrap();
            assert!(c.load_rt0 && c.load_rt.iter().all(|&l| l), "{w}: the draw's job loads all four");
            assert_eq!(jobs[1].draws.len(), 1, "{w}: one draw");
            let st = &jobs[1].draws[0];
            assert!(!st.scissor, "{w}: no scissor");
            for rt in 0..4 {
                let want = if rt == at { 0x7 } else { 0xf };
                assert_eq!(rt_mask(st, rt), want, "{w}: RT {rt}'s write mask");
            }
        }
    }
}

/// Four RGBA8 targets: no RT is alpha-less, none is forced, in the clear job
/// or the load job.
#[test]
fn four_rgba8_targets_force_no_alpha() {
    let _g = rig();
    let jobs = scene(&[GL_RGBA8; 4], || {
        clear_four();
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        drawn(|| {});
    });
    assert_eq!(jobs.len(), 2, "{jobs:?}");
    for j in &jobs {
        let c = j.clear.as_ref().unwrap();
        assert_eq!(j.no_alpha_rt, [false; 3]);
        assert_eq!((c.force_alpha_1, c.force_alpha_1_rt), (false, [false; 3]));
    }
    let (t, c) = (&jobs[0].target, jobs[0].clear.as_ref().unwrap());
    for rt in 0..4 {
        assert_eq!(clear_word(t, c, rt), word(rt), "RT {rt}'s clear colour");
    }
    for rt in 0..4 {
        assert_eq!(rt_mask(&jobs[1].draws[0], rt), 0xf, "RT {rt} writes every channel");
    }
}

/// An integer RT without alpha (GL_R32I at draw buffer 1) is alpha-less to
/// the back end but is not forced: Mesa forces alpha only for a format whose
/// alpha is X (`util_format_has_alpha1`, v3dx_rcl.c:99), which no integer
/// format is. The alpha-less GL_RGB8 beside it at draw buffer 2 is.
#[test]
fn an_integer_rt_without_alpha_is_not_forced() {
    let _g = rig();
    let jobs = scene(&[GL_RGBA8, GL_R32I, GL_RGB8, GL_RGBA8], || {
        let i = [7i32, 0, 0, 0];
        let f = colour(0);
        // SAFETY: four-element arrays.
        unsafe {
            glClearBufferfv(GL_COLOR, 0, f.as_ptr());
            glClearBufferiv(GL_COLOR, 1, i.as_ptr());
            glClearBufferfv(GL_COLOR, 2, f.as_ptr());
            glClearBufferfv(GL_COLOR, 3, f.as_ptr());
        }
    });
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    let c = jobs[0].clear.as_ref().unwrap();
    assert_eq!(jobs[0].no_alpha_rt, [true, true, false], "R32I and RGB8 have no alpha bits");
    assert_eq!(c.force_alpha_1_rt, [false, true, false], "the RGB8 RT alone is forced");
    assert!(jobs[0].target.typed, "an integer RT makes the job typed");
    assert_eq!(c.clear_rt[1][0], 7, "the R32I RT's clear word");
}

/* ---- the scissor box and the per-RT masks ----------------------------------- */

/// glScissor's box (min inclusive, max exclusive) as the draw state holds it.
const BOX: [GLint; 4] = [2, 1, 5, 3];
const WANT_BOX: [u32; 4] = [2, 1, 7, 4];

fn draw_box(st: &V3dJobState) -> [u32; 4] {
    [st.scissor_minx, st.scissor_miny, st.scissor_maxx, st.scissor_maxy]
}

/// A draw under a scissor box and glColorMask(R, -, B, A) over four targets
/// with an alpha-less one at draw buffer 1 or 2: the job's draw carries the
/// box, RT 0 and the RGBA8 RTs the GL's mask (R|B|A), the alpha-less RT the
/// same without alpha (R|B), and the job forces that RT's alpha alone.
#[test]
fn a_scissored_masked_draw_reaches_the_job_with_each_rts_mask() {
    let _g = rig();
    for fmt in ALPHALESS {
        for at in [1usize, 2] {
            let w = format!("{fmt:#x} at {at}");
            let jobs = scene(&formats(fmt, at), || {
                drawn(|| unsafe {
                    glEnable(GL_SCISSOR_TEST);
                    glScissor(BOX[0], BOX[1], BOX[2], BOX[3]);
                    glColorMask(1, 0, 1, 1);
                })
            });
            assert_eq!(jobs.len(), 1, "{w}: {jobs:?}");
            assert_eq!(jobs[0].draws.len(), 1, "{w}: one draw");
            let st = &jobs[0].draws[0];
            assert!(st.scissor, "{w}: the scissor test is on");
            assert_eq!(draw_box(st), WANT_BOX, "{w}: the GL's box");
            for rt in 0..4 {
                let want = if rt == at { 0x5 } else { 0xd };
                assert_eq!(rt_mask(st, rt), want, "{w}: RT {rt}'s write mask");
            }
            assert_eq!(jobs[0].clear.as_ref().unwrap().force_alpha_1_rt, forced(at), "{w}");
        }
    }
}

/// A clear the TLB cannot do (scissored and colour-masked) over four targets
/// with an alpha-less one: one quad whose state carries the GL's box, whose
/// RGBA8 RTs carry the GL's mask (R|B|A) and whose alpha-less RT keeps the
/// GL's colour channels (R|B; its alpha bit is the clear path's, item
/// clear-channel-mask, and not pinned here); nothing is TLB-cleared, all
/// four are loaded, the alpha-less RT's load forced.
#[test]
fn a_scissored_masked_clear_quad_reaches_the_job_with_each_rts_mask() {
    let _g = rig();
    for fmt in ALPHALESS {
        for at in [1usize, 2] {
            let w = format!("{fmt:#x} at {at}");
            let jobs = scene(&formats(fmt, at), || unsafe {
                glEnable(GL_SCISSOR_TEST);
                glScissor(BOX[0], BOX[1], BOX[2], BOX[3]);
                glColorMask(1, 0, 1, 1);
                glClearColor(0.25, 0.5, 0.75, 1.0);
                glClear(GL_COLOR_BUFFER_BIT);
            });
            assert_eq!(jobs.len(), 1, "{w}: {jobs:?}");
            assert_eq!(jobs[0].draws.len(), 1, "{w}: one clear quad");
            let st = &jobs[0].draws[0];
            assert!(st.scissor, "{w}: the scissor test is on");
            assert_eq!(draw_box(st), WANT_BOX, "{w}: the GL's box");
            for rt in 0..4 {
                if rt == at {
                    assert_eq!(rt_mask(st, rt) & 0x7, 0x5, "{w}: RT {rt}'s colour channels");
                } else {
                    assert_eq!(rt_mask(st, rt), 0xd, "{w}: RT {rt}'s write mask");
                }
            }
            let c = jobs[0].clear.as_ref().unwrap();
            assert!(c.load_rt0 && c.load_rt.iter().all(|&l| l), "{w}: all four loaded, none TLB-cleared");
            assert_eq!(c.force_alpha_1_rt, forced(at), "{w}: the alpha-less load is forced");
        }
    }
}
