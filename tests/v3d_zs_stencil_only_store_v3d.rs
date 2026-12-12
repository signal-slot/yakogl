// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! HOST-ONLY: a D24S8 object attached to a framebuffer as
//! GL_STENCIL_ATTACHMENT alone (no depth attachment) is loaded, stored and
//! cleared as its stencil only, on the V3D 4.2 back end (issue #27326,
//! defect D-C). Nothing here ran on a board.
//!
//! Mesa 26.2.1's v3d loads and stores a zsbuf by the buffers the job
//! touches (v3dx_rcl.c:173-180 zs_buffer_from_pipe_bits, :207-234 loads,
//! :285-309 stores): a job that touches only the stencil of a D24S8 zsbuf
//! loads and stores buffer STENCIL (10) with the D24S8 layout, never Z+S
//! (ZSTENCIL, 11), so the depth bits of the object stay as they were. Before
//! the fix yakogl stored ZSTENCIL from such a framebuffer and its whole
//! clear left the tile's Z (1.0 or the clear depth) in the object's depth
//! bits, which a framebuffer sharing or re-attaching the object as depth
//! then read (dEQP-GLES3.functional.fbo.render.shared_depth_stencil.*,
//! recreate_depth_stencil.*, stencil_clear.*; family
//! v3d-fbo-render-depth-stencil).
//!
//! The rig is tests/es3_mrt_ds_clear_v3d.rs's: the real GL core and V3D back
//! end, the job builder stood in for (it records each job's `V3dJobClear`).
//! `store_buffer` / `load_buffer` read that record the way
//! driver/src/v3d/v3d_job.c chooses the packets' buffer (`split =
//! s_address != 0`: Z or ZSTENCIL from `zs_*`, STENCIL from `s_*`). Both
//! ways of keeping depth and stencil are checked: one buffer per id (the
//! default) and the halves apart (`v3d_split_zs`, YAKOGL_V3D_SPLIT_ZS /
//! OSAL_QUERY_V3D_SPLIT_ZS, the Pi 4's setting). The stand-in OSAL answers
//! no OSAL_QUERY_V3D_S8_STENCIL, so every stencil half here is D24S8.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d_zs_stencil_only_store_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]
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
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::{v3d_split_zs, yakogl_backend_v3d};
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;
/* ---- the job builder: records, draws nothing ---- */

/// A draw the job builder was handed: its state words.
#[derive(Clone, Debug)]
struct SeenDraw {
    st: V3dJobState,
}

#[derive(Default)]
struct Seen {
    jobs: Vec<V3dJobTarget>,
    clears: Vec<V3dJobClear>,
    draws: Vec<SeenDraw>,
    log: Vec<String>,
    /// Draws the back end refused (`v3d_refused_draws`) while the scene ran.
    refused: u32,
}

static SEEN: Mutex<Seen> =
    Mutex::new(Seen { jobs: Vec::new(), clears: Vec::new(), draws: Vec::new(), log: Vec::new(), refused: 0 });

fn seen<R>(f: impl FnOnce(&mut Seen) -> R) -> R {
    f(&mut SEEN.lock().unwrap_or_else(|e| e.into_inner()))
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
    seen(|s| s.jobs.push(t));
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job and a draw whose pointers live for the call.
    let (j, d) = unsafe { (&mut *j, &*d) };
    j.draws += 1;
    // SAFETY: the job's BCL is live; the draw's state lives for the call.
    unsafe {
        (*j.bcl).used += 120;
        let rec = SeenDraw { st: *d.st };
        seen(|s| s.draws.push(rec));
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
    // SAFETY: the backend passes its live job and clear; its lists are live.
    unsafe {
        seen(|s| s.clears.push(*c));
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_zs_stencil_only");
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
            assert_eq!(yakogl::backend::init(), 0, "{:?}", seen(|s| s.log.clone()));
            assert!(!context::gl_context_create(32, 32).is_null(), "{:?}", seen(|s| s.log.clone()));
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

const W: GLsizei = 24;
const H: GLsizei = 16;

/* ---- what the job builder makes of a recorded clear ---------------------- */

/// V3D 4.2 LOAD/STORE_TILE_BUFFER_GENERAL buffer numbers (v3d_packet_v42.xml).
const BUF_Z: u32 = 9;
const BUF_STENCIL: u32 = 10;
const BUF_ZSTENCIL: u32 = 11;

/// The depth/stencil buffers v3d_job.c stores from `c` (store_general,
/// after the RTs): `zs_*` as Z with the halves apart (`s_address` set), else
/// ZSTENCIL; then `s_*` as STENCIL.
fn store_buffers(c: &V3dJobClear) -> Vec<(u32, u32)> {
    let split = c.s_address != 0;
    let mut v = vec![];
    if c.zs_address != 0 && c.zs_store {
        v.push((if split { BUF_Z } else { BUF_ZSTENCIL }, c.zs_address));
    }
    if split && c.s_store {
        v.push((BUF_STENCIL, c.s_address));
    }
    v
}

/// The same for the loads (stencil first, then Z or ZSTENCIL).
fn load_buffers(c: &V3dJobClear) -> Vec<(u32, u32)> {
    let split = c.s_address != 0;
    let mut v = vec![];
    if split && c.s_load {
        v.push((BUF_STENCIL, c.s_address));
    }
    if c.zs_address != 0 && c.zs_load {
        v.push((if split { BUF_Z } else { BUF_ZSTENCIL }, c.zs_address));
    }
    v
}

/* ---- programs and draws ---------------------------------------------------- */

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

/// One stencil-tested triangle over the whole target at depth `z`: stencil
/// EQUAL `reference`, INCR on pass, depth test as `depth` says.
fn stencil_draw(reference: GLint, depth: bool, z: f32) {
    static TRI: Mutex<[f32; 12]> = Mutex::new([0.0; 12]);
    let v =
        shader(GL_VERTEX_SHADER, "#version 300 es\nin vec4 a_position;\nvoid main() { gl_Position = a_position; }\n");
    let f = shader(
        GL_FRAGMENT_SHADER,
        "#version 300 es\nprecision mediump float;\nout vec4 o;\nvoid main() { o = vec4(0.5, 1.0, 0.2, 1.0); }\n",
    );
    let name = CString::new("a_position").unwrap();
    let mut t = TRI.lock().unwrap_or_else(|e| e.into_inner());
    *t = [-1.0, -1.0, z, 1.0, 3.0, -1.0, z, 1.0, -1.0, 3.0, z, 1.0];
    // SAFETY: plain GL calls on handles just made; the array is a static
    // the draw reads.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, name.as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link: {:?}", seen(|s| s.log.clone()));
        glUseProgram(p);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_EQUAL, reference, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_INCR);
        if depth {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
        }
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, t.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glDisable(GL_STENCIL_TEST);
        glDisable(GL_DEPTH_TEST);
        glUseProgram(0);
        glDeleteProgram(p);
        glDeleteShader(v);
        glDeleteShader(f);
    }
}

/* ---- the scene ---------------------------------------------------------------- */

/// How the D24S8 object is made and attached.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ds {
    /// A renderbuffer at GL_STENCIL_ATTACHMENT alone.
    RboStencilOnly,
    /// A texture at GL_STENCIL_ATTACHMENT alone.
    TexStencilOnly,
    /// A renderbuffer at GL_DEPTH_STENCIL_ATTACHMENT.
    RboDepthStencil,
}

/// An RGBA8 colour renderbuffer and the D24S8 object `ds` in one
/// framebuffer, `f` run under it and flushed (the halves apart when
/// `split`). What the job builder recorded, and the GL errors raised.
fn scene(ds: Ds, split: bool, f: impl FnOnce()) -> (Seen, Vec<GLenum>) {
    let (mut fb, mut col, mut obj) = (0, 0, 0);
    let was = v3d_split_zs(split);
    // SAFETY: plain GL calls with room for the names each writes.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut col);
        glBindRenderbuffer(GL_RENDERBUFFER, col);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W, H);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, col);
        match ds {
            Ds::TexStencilOnly => {
                glGenTextures(1, &mut obj);
                glBindTexture(GL_TEXTURE_2D, obj);
                glTexStorage2D(GL_TEXTURE_2D, 1, GL_DEPTH24_STENCIL8, W, H);
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_TEXTURE_2D, obj, 0);
            }
            _ => {
                glGenRenderbuffers(1, &mut obj);
                glBindRenderbuffer(GL_RENDERBUFFER, obj);
                glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, W, H);
                let point = if ds == Ds::RboDepthStencil { GL_DEPTH_STENCIL_ATTACHMENT } else { GL_STENCIL_ATTACHMENT };
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, point, GL_RENDERBUFFER, obj);
            }
        }
        let log = seen(|s| s.log.clone());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{ds:?}: {log:?}");
        glViewport(0, 0, W, H);
        while glGetError() != GL_NO_ERROR {}
        seen(|s| *s = Seen::default());
        let before = yakogl::v3d::backend::v3d_refused_draws();
        f();
        glFinish();
        let refused = yakogl::v3d::backend::v3d_refused_draws().wrapping_sub(before);
        let mut errs = vec![];
        loop {
            let e = glGetError();
            if e == GL_NO_ERROR {
                break;
            }
            errs.push(e);
        }
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(1, &col);
        if ds == Ds::TexStencilOnly {
            glDeleteTextures(1, &obj);
        } else {
            glDeleteRenderbuffers(1, &obj);
        }
        glFinish();
        let mut s = seen(core::mem::take);
        s.refused = refused;
        v3d_split_zs(was);
        (s, errs)
    }
}

/// glClear of colour, depth and stencil, then a stencil-tested draw (and a
/// depth-tested one where the framebuffer has a depth), in one job; then a
/// second job that draws again, after a flush, so it starts from what the
/// first stored.
fn clear_draw_flush_draw(depth: bool) {
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.25, 0.5, 0.75, 1.0);
        glClearDepthf(0.25);
        glClearStencil(0x5a);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    }
    stencil_draw(0x5a, depth, 0.0);
    // SAFETY: plain GL calls.
    unsafe { glFlush() };
    stencil_draw(0x5b, depth, -0.5);
}

const WAYS: [(bool, &str); 2] = [(false, "one buffer per id"), (true, "halves apart")];

/* ---- a D24S8 attached as stencil only ---------------------------------------- */

/// Every job into a framebuffer whose D24S8 renderbuffer or texture is its
/// GL_STENCIL_ATTACHMENT alone stores buffer STENCIL (10) into the object's
/// buffer, never ZSTENCIL (11) or Z, and loads it the same way; the stencil
/// half is D24S8. The second job loads the stencil the first stored.
#[test]
fn a_stencil_only_d24s8_is_stored_and_loaded_as_stencil_alone() {
    let _g = rig();
    for ds in [Ds::RboStencilOnly, Ds::TexStencilOnly] {
        for (split, way) in WAYS {
            let w = format!("{ds:?}, {way}");
            let (s, errs) = scene(ds, split, || clear_draw_flush_draw(false));
            assert!(errs.is_empty() && s.refused == 0, "{w}: {errs:x?} {:?}", s.log);
            assert_eq!((s.clears.len(), s.draws.len()), (2, 2), "{w}: two jobs, one draw each");
            assert!(s.draws.iter().all(|d| d.st.stencil_enabled), "{w}: the draws test the stencil");
            let (first, second) = (&s.clears[0], &s.clears[1]);
            assert_ne!(first.s_address, 0, "{w}: the object's buffer is the job's stencil half");
            assert!(!first.s_s8, "{w}: the stencil half is the D24S8 object's layout");
            for (n, c) in s.clears.iter().enumerate() {
                assert_eq!(c.zs_address, 0, "{w}: job {n} names no Z or Z/S buffer");
                assert_eq!(c.s_address, first.s_address, "{w}: job {n} keeps the one buffer");
                assert_eq!(store_buffers(c), vec![(BUF_STENCIL, c.s_address)], "{w}: job {n} stores STENCIL alone");
            }
            assert!(load_buffers(first).is_empty(), "{w}: job 0 starts from the clear");
            assert_eq!(load_buffers(second), vec![(BUF_STENCIL, second.s_address)], "{w}: job 1 loads STENCIL alone");
        }
    }
}

/// A whole glClear(DEPTH|STENCIL) of a stencil-only D24S8 framebuffer, with
/// no draw: the clear's stencil is stored into the object as STENCIL, and
/// no Z (the tile's 1.0 or the clear depth) reaches it: no Z or Z/S store,
/// no Z/S buffer at all in the job.
#[test]
fn a_whole_clear_of_a_stencil_only_d24s8_writes_no_depth_into_it() {
    let _g = rig();
    for ds in [Ds::RboStencilOnly, Ds::TexStencilOnly] {
        for (split, way) in WAYS {
            let w = format!("{ds:?}, {way}");
            let (s, errs) = scene(ds, split, || unsafe {
                glClearDepthf(0.25);
                glClearStencil(0x33);
                glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
                glFlush();
                /* a later job on the same framebuffer: loads the stencil */
                stencil_draw(0x33, false, 0.0);
            });
            assert!(errs.is_empty() && s.refused == 0, "{w}: {errs:x?} {:?}", s.log);
            assert!(!s.clears.is_empty(), "{w}: a job ran");
            for (n, c) in s.clears.iter().enumerate() {
                assert_eq!(c.zs_address, 0, "{w}: job {n}: no Z/S buffer, so no Z clear is stored");
                assert!(!c.zs_store && !c.zs_load, "{w}: job {n}");
                assert!(
                    store_buffers(c).iter().all(|&(b, _)| b == BUF_STENCIL),
                    "{w}: job {n} stores only STENCIL: {:?}",
                    store_buffers(c)
                );
            }
            let last = s.clears.last().unwrap();
            assert_eq!(load_buffers(last), vec![(BUF_STENCIL, last.s_address)], "{w}: the stencil is loaded back");
        }
    }
}

/* ---- the depth+stencil attachment is unchanged ------------------------------- */

/// The same D24S8 at GL_DEPTH_STENCIL_ATTACHMENT: one buffer, stored and
/// loaded as ZSTENCIL (11), both ways (the halves are apart only for two
/// different objects, `zs_keys`).
#[test]
fn a_depth_stencil_attachment_still_stores_zstencil() {
    let _g = rig();
    for (split, way) in WAYS {
        let w = way;
        let (s, errs) = scene(Ds::RboDepthStencil, split, || clear_draw_flush_draw(true));
        assert!(errs.is_empty() && s.refused == 0, "{w}: {errs:x?} {:?}", s.log);
        assert_eq!((s.clears.len(), s.draws.len()), (2, 2), "{w}: two jobs, one draw each");
        for (n, c) in s.clears.iter().enumerate() {
            assert_ne!(c.zs_address, 0, "{w}: job {n}");
            assert_eq!(c.s_address, 0, "{w}: job {n}: one buffer");
            assert_eq!(store_buffers(c), vec![(BUF_ZSTENCIL, c.zs_address)], "{w}: job {n} stores ZSTENCIL");
        }
        let second = &s.clears[1];
        assert_eq!(load_buffers(second), vec![(BUF_ZSTENCIL, second.zs_address)], "{w}: job 1 loads ZSTENCIL");
    }
}
