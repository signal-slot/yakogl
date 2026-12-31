// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A V3D 4.2 draw reports the time of its back-end steps (draw_steps.rs;
//! issue #34069).
//!
//! Through the real GL core (a `report-es2` build) and the real V3D back end
//! (rig of tests/v3d_es2ctx_drift_uniforms.rs: the job builder is stood in
//! for, the texture layout and tiling are the real driver/src/v3d/v3d_tex.c).
//! The OSAL's clock moves 1 ns a read, and by a large amount of its own
//! inside the job builder's begin, end and draw and inside a texture's state
//! record,
//! so each of those has to come out under its step. It pins:
//!
//! - a draw that opens a job and makes a texture's state reports BackRest, BackDs,
//!   BackTextures, BackFrame, BackVertex and BackEmit, and no BackUniforms;
//! - a draw into the open job spends neither a job's begin nor a state;
//! - a clear that ends the job and draws a quad reports the end and the begin
//!   under BackDs and the quad's job draw under BackEmit;
//! - in each, the back end's steps add up to the clock's advance from its
//!   first read to its last: no time between two laps is left out.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 --test v3d_draw_steps
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "shaderc-online", feature = "gpu-v3d", feature = "host-test", feature = "report-es2"))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use yakogl::draw_steps::{OsalDrawStats, Step};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::{v3d_refused_draws, yakogl_backend_v3d};
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- the clock, and what moves it ---- */

static CLOCK: AtomicU64 = AtomicU64::new(0);
/// The clock's answers since the last report.
static READS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

/// What each stand-in adds to the clock: far apart, so that a step's ns says
/// which of them it holds.
const END_NS: u64 = 1 << 16;
const BEGIN_NS: u64 = 1 << 20;
const STATE_NS: u64 = 1 << 24;
const DRAW_NS: u64 = 1 << 28;

fn spend(ns: u64) {
    CLOCK.fetch_add(ns, Ordering::Relaxed);
}

/// One reported scope, and the clock reads since the report before it.
struct Report {
    stats: OsalDrawStats,
    reads: Vec<u64>,
}

static REPORTS: Mutex<Vec<Report>> = Mutex::new(Vec::new());

/* ---- the job builder: records, draws nothing ---- */

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log_lines() -> Vec<String> {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
    spend(BEGIN_NS);
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, _d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job; its lists are live.
    unsafe {
        (*j).draws += 1;
        (*(*j).bcl).used += 120;
    }
    spend(DRAW_NS);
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
    spend(END_NS);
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_draw_steps");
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
            if stringify!($name) == "v3d_tex_state_from_layout" {
                spend(STATE_NS);
            }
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
    use yakogl::osal::{
        OSAL_QUERY_CLOCK_NS, OSAL_QUERY_DRAW_STATS, OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU,
        OSAL_QUERY_V3D_TILED_BUDGET, OSAL_QUERY_V3D_VPM_BYTES,
    };
    if what == OSAL_QUERY_CLOCK_NS && out_sz == 8 {
        let now = CLOCK.fetch_add(1, Ordering::Relaxed);
        READS.lock().unwrap_or_else(|e| e.into_inner()).push(now);
        // SAFETY: a u64 out-parameter.
        unsafe { *(out as *mut u64) = now };
        return 0;
    }
    if what == OSAL_QUERY_DRAW_STATS && out_sz == size_of::<OsalDrawStats>() {
        // SAFETY: the library's report of the size checked above.
        let stats = unsafe { *(out as *const OsalDrawStats) };
        let reads = core::mem::take(&mut *READS.lock().unwrap_or_else(|e| e.into_inner()));
        REPORTS.lock().unwrap_or_else(|e| e.into_inner()).push(Report { stats, reads });
        return 0;
    }
    /* the kept tiled copies of image T5 (driver/samples/zephyr/deqp/texture-2048.conf),
     * the one Pi 4 image that samples the 2048x2048 textures of texture.size.2d */
    if what == OSAL_QUERY_V3D_TILED_BUDGET && out_sz == 4 {
        // SAFETY: a u32 out-parameter.
        unsafe { *(out as *mut u32) = 25_165_824 };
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

/* ---- the draws ---- */

const SIZE: u32 = 32;

const VS: &CStr = c"attribute vec4 p;\nvoid main() { gl_Position = p; }\n";
const FS: &CStr = c"precision mediump float;\n\
    uniform sampler2D tex;\n\
    void main() { gl_FragColor = texture2D(tex, vec2(0.5)); }\n";

static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

/// The back end's steps of a draw.
const BACK: [Step; 7] = [
    Step::BackRest,
    Step::BackDs,
    Step::BackTextures,
    Step::BackFrame,
    Step::BackUniforms,
    Step::BackVertex,
    Step::BackEmit,
];

fn shader(ty: GLenum, text: &CStr) -> GLuint {
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [text.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile; {:?}", log_lines());
        s
    }
}

/// The back end's report of the one call `f` makes: the reports are a
/// draw's two, the GL core's own scope and then the back end's, each with no
/// lap lost. Also checked: the back end's steps add up to the clock's advance
/// across its reads.
fn back_report(what: &str, f: impl FnOnce()) -> [u64; 7] {
    REPORTS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    READS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    f();
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!((e, v3d_refused_draws()), (GL_NO_ERROR, 0), "{what}: error, refused draws; {:?}", log_lines());
    let reports = core::mem::take(&mut *REPORTS.lock().unwrap_or_else(|e| e.into_inner()));
    let back: Vec<&Report> = reports.iter().filter(|r| BACK.iter().any(|&s| r.stats.ns[s as usize] != 0)).collect();
    assert_eq!(back.len(), 1, "{what}: one back-end scope, of {}", reports.len());
    let r = back[0];
    assert_eq!((r.stats.untimed, r.stats.upload), (0, 0), "{what}");
    let ns = BACK.map(|s| r.stats.ns[s as usize]);
    assert_eq!(r.stats.ns.iter().sum::<u64>(), ns.iter().sum::<u64>(), "{what}: the back end's steps only");
    let span = r.reads[r.reads.len() - 1] - r.reads[0];
    assert_eq!(ns.iter().sum::<u64>(), span, "{what}: {ns:?} leaves time out between two laps");
    ns
}

/// Which of the stand-ins' times (END, BEGIN, STATE, DRAW) a step holds, as
/// how often each: what is left below END_NS is clock reads.
fn held(ns: u64) -> [u64; 4] {
    [(ns / END_NS) % 16, (ns / BEGIN_NS) % 16, (ns / STATE_NS) % 16, ns / DRAW_NS]
}

#[test]
fn a_draw_reports_each_back_end_step_it_passes_through() {
    // SAFETY: statics; this module's one test is its only GL caller.
    unsafe {
        osal_set_ops(osal());
        yakogl::backend::g_backend = &yakogl_backend_v3d;
        assert_eq!(yakogl::backend::init(), 0, "{:?}", log_lines());
        assert!(!context::gl_context_create(SIZE, SIZE).is_null(), "{:?}", log_lines());
    }
    let (vs, fs) = (shader(GL_VERTEX_SHADER, VS), shader(GL_FRAGMENT_SHADER, FS));
    let texels = [0x80u8; 4 * 4 * 4];
    // SAFETY: plain GL calls; the texels and TRI outlive what reads them.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, vs);
        glAttachShader(p, fs);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        glUseProgram(p);
        let mut t = 0;
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGBA as GLint,
            4,
            4,
            0,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            texels.as_ptr() as *const c_void,
        );
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        assert_eq!(glGetError(), GL_NO_ERROR, "setup; {:?}", log_lines());
    }
    // SAFETY: TRI is static and outlives the draw.
    let draw = || unsafe { glDrawArrays(GL_TRIANGLES, 0, 3) };

    /* opens the job and makes the texture's state */
    let ns = back_report("the first draw", draw);
    let [rest, ds, textures, frame, uniforms, vertex, emit] = ns;
    for (what, v) in [("rest", rest), ("textures", textures), ("frame", frame), ("vertex", vertex)] {
        assert_ne!(v, 0, "{what}: {ns:?}");
    }
    assert_eq!(uniforms, 0, "{ns:?}");
    assert_eq!(held(ds), [0, 1, 0, 0], "BackDs holds the job's begin: {ns:?}");
    assert_eq!(held(textures), [0, 0, 1, 0], "BackTextures holds the texture's state: {ns:?}");
    assert_eq!(held(emit), [0, 0, 0, 1], "BackEmit holds the job builder's draw: {ns:?}");
    for v in [rest, frame, vertex] {
        assert_eq!(held(v), [0; 4], "{ns:?}");
    }

    /* into the open job, which keeps the texture's state */
    let ns = back_report("the second draw", draw);
    let [rest, ds, textures, frame, uniforms, vertex, emit] = ns;
    for v in [rest, ds, textures, frame, vertex] {
        assert_ne!(v, 0, "{ns:?}");
        assert_eq!(held(v), [0; 4], "{ns:?}");
    }
    assert_eq!(uniforms, 0, "{ns:?}");
    assert_eq!(held(emit), [0, 0, 0, 1], "{ns:?}");

    /* a masked clear after draws: the job ends, another begins, and the
     * colour the TLB cannot clear is a quad drawn into it */
    let ns = back_report("a masked glClear", || {
        // SAFETY: plain GL calls.
        unsafe {
            glColorMask(1, 0, 0, 0);
            glEnable(GL_DEPTH_TEST);
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
            glFlush();
        }
    });
    let [_, ds, textures, frame, uniforms, vertex, emit] = ns;
    for v in [ds, textures, frame, vertex] {
        assert_ne!(v, 0, "{ns:?}");
    }
    assert_eq!(uniforms, 0, "{ns:?}");
    assert_eq!(held(ds), [1, 1, 0, 0], "BackDs holds the job's end and the next one's begin: {ns:?}");
    assert_eq!(held(emit), [0, 0, 0, 1], "BackEmit holds the quad's job draw: {ns:?}");
}
