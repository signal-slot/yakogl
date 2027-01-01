// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D back ends across the wrap of their 32-bit kick counter (issue
//! #29208; the rule is src/core/kick_order.rs): a finished job reads
//! finished, a running one pending, and a wait takes the job it is for.
//!
//! GL and EGL calls run through the GL core against the REAL table of the
//! build, 4.2 (src/v3d/backend.rs) or 7.1 (src/v3d/table71.rs), with the
//! counter set a few kicks before `u32::MAX` (`set_last_kick`). The OSAL is a
//! stand-in whose jobs finish only when the test says so ([`complete`]) or
//! the library waits; each wait is kept with its fence. Fences are 64 bits
//! wide and do not wrap, so they say which job an id meant.
//!
//! The 4.2 table's job builder is stood in for by fakes, its texture layout
//! is the real C (`driver/src/v3d/v3d_tex.c`, built with `cc`); the 7.1 table
//! stands on tests/v3d71_table_rig.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table

#![cfg(all(
    feature = "host-test",
    feature = "gpu-v3d",
    feature = "shaderc-online",
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
/* the fakes and trampolines take the C functions' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

#[cfg(feature = "gpu-v3d71")]
mod v3d71_table_rig;

use core::ffi::c_void;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

use yakogl::backend::{kick_id, kick_pending, wait_kick};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

#[cfg(not(feature = "gpu-v3d71"))]
use rig42::{install, log_lines, Base};
#[cfg(feature = "gpu-v3d71")]
use rig71::{install, log_lines, Base};
#[cfg(not(feature = "gpu-v3d71"))]
use yakogl::v3d::backend::set_last_kick;
#[cfg(feature = "gpu-v3d71")]
use yakogl::v3d::table71::set_last_kick;

/// The 7.1 table on its rig.
#[cfg(feature = "gpu-v3d71")]
mod rig71 {
    pub use crate::v3d71_table_rig::{log_lines, Rig as Base};

    pub fn install() -> Base {
        crate::v3d71_table_rig::rig()
    }
}

/// The 4.2 table on fakes of the job builder, the real texture layout code
/// and host memory.
#[cfg(not(feature = "gpu-v3d71"))]
mod rig42 {
    use core::ffi::{c_char, c_int, c_void, CStr};
    use std::collections::BTreeMap;
    use std::ffi::CString;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::{Mutex, MutexGuard, OnceLock};

    use yakogl::osal::{
        osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_JOB_OPEN,
        OSAL_QUERY_V3D_VPM_BYTES,
    };
    use yakogl::v3d::backend::yakogl_backend_v3d;
    use yakogl::v3d::ffi::*;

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
            let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_kick_wrap");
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
        trampoline!(v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool);
        trampoline!(v3d_tex_pack_sampler(out: *mut u8, s: *const V3dSampler) -> bool);
        trampoline!(v3d_tex_pack_sampler_compare(out: *mut u8, s: *const V3dSampler, compare_op: u32) -> bool);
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
    unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, _d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
        // SAFETY: the backend passes its live job, whose BCL is live.
        unsafe {
            (*j).draws += 1;
            (*(*j).bcl).used += 120;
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
    unsafe extern "C" fn v3d_frame_alloc_sizes(
        t: *const V3dTiling,
        _draws: u32,
        _page: u32,
        ta: *mut u32,
        ts: *mut u32,
    ) {
        // SAFETY: the backend's parameters.
        unsafe {
            let n = (*t).tiles_x * (*t).tiles_y;
            *ta = n * 128 + 8192;
            *ts = n * 256;
        }
    }
    /* ---- the platform: host memory, fences in submit order ---------------------- */

    const GPU_BASE: u64 = 0x0100_0000;

    #[derive(Default)]
    struct Platform {
        next: u64,
        /// By GPU address: the memory (u64 backing, so every u32 view of it
        /// is aligned) and its size. Kept after a free: nothing here runs a
        /// job, and the GL core may point at memory of an earlier test.
        allocs: BTreeMap<u64, (Box<[u64]>, usize)>,
        submitted: i64,
        completed: i64,
        log: Vec<String>,
    }

    static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

    fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
        let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(Platform::default))
    }

    pub fn log_lines() -> Vec<String> {
        with_platform(|p| p.log.clone())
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
            p.allocs.insert(gpu, (mem, size));
            0
        })
    }

    unsafe extern "C" fn p_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
        0
    }

    unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

    unsafe extern "C" fn p_submit(_kick: *const c_void, _len: usize) -> i64 {
        with_platform(|p| {
            p.submitted += 1;
            p.submitted
        })
    }

    unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
        with_platform(|p| p.completed = p.completed.max(fence));
        0
    }

    unsafe extern "C" fn p_completed() -> i64 {
        with_platform(|p| p.completed)
    }

    unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
        if what == OSAL_QUERY_V3D_VPM_BYTES && out_sz == 4 {
            // SAFETY: a u32 out-parameter.
            unsafe { *(out as *mut u32) = 65536 };
            return 0;
        }
        if what == OSAL_QUERY_V3D_CPU_OF_GPU && out_sz == size_of::<OsalV3dCpuOf>() {
            // SAFETY: the backend's in/out struct of that size.
            let q = unsafe { &mut *(out as *mut OsalV3dCpuOf) };
            return with_platform(|p| match p.allocs.range(..=q.gpu).next_back() {
                Some((base, (mem, size))) if q.gpu + q.bytes <= base + *size as u64 => {
                    q.cpu = (mem.as_ptr() as *mut u8).wrapping_add((q.gpu - base) as usize) as *mut c_void;
                    0
                }
                _ => -22,
            });
        }
        if what == OSAL_QUERY_V3D_JOB_OPEN && out_sz == 4 {
            return 0;
        }
        -22 /* the default budgets, no TFU, no clock */
    }

    /// The library logs every line as `log("%s", line)` (`osal::log_str`), so a
    /// two-pointer function takes it (see tests/depth_resolve_v3d.rs).
    unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
        // SAFETY: the library passes a NUL-terminated line.
        let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
        with_platform(|p| p.log.push(s));
    }

    type LogFn = unsafe extern "C" fn(*const c_char, ...);

    /// The installed platform; the back end is shut down when it is dropped.
    pub struct Base(#[allow(dead_code)] MutexGuard<'static, ()>);

    impl Drop for Base {
        fn drop(&mut self) {
            yakogl::backend::shutdown();
        }
    }

    pub fn install() -> Base {
        static LOCK: Mutex<()> = Mutex::new(());
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        with_platform(|p| p.log.clear());
        // SAFETY: see p_log2: the library only ever calls it with ("%s", line).
        let log = unsafe { core::mem::transmute::<unsafe extern "C" fn(*const c_char, *const c_char), LogFn>(p_log2) };
        let ops = OsalOps {
            init: None,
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
        };
        // SAFETY: statics; the lock serialises the tests.
        unsafe {
            osal_set_ops(Box::leak(Box::new(ops)));
            yakogl::backend::g_backend = &yakogl_backend_v3d;
        }
        Base(g)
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
}

/* ---- the jobs the test watches: a layer over either rig's OSAL --------------- */

struct Jobs {
    base: Option<&'static OsalOps>,
    /// The fence of the last job submitted, and how many were.
    last: i64,
    submits: usize,
    /// Every fence waited for, in order.
    waits: Vec<i64>,
    /// The jobs the test finished.
    done: i64,
}

static JOBS: Mutex<Jobs> = Mutex::new(Jobs { base: None, last: 0, submits: 0, waits: Vec::new(), done: 0 });

fn watched() -> MutexGuard<'static, Jobs> {
    JOBS.lock().unwrap_or_else(|e| e.into_inner())
}

fn base() -> &'static OsalOps {
    watched().base.expect("the rig's OSAL")
}

unsafe extern "C" fn w_init(_platform_arg: *mut c_void) -> i32 {
    0
}

unsafe extern "C" fn w_submit(kick: *const c_void, len: usize) -> i64 {
    // SAFETY: the library's call, passed on.
    let fence = unsafe { base().submit.unwrap()(kick, len) };
    let mut j = watched();
    j.last = fence;
    j.submits += 1;
    fence
}

unsafe extern "C" fn w_wait(fence: i64, timeout_us: i64) -> i32 {
    watched().waits.push(fence);
    // SAFETY: the library's call, passed on.
    unsafe { base().wait.unwrap()(fence, timeout_us) }
}

unsafe extern "C" fn w_completed() -> i64 {
    // SAFETY: a plain query.
    let c = unsafe { base().completed.unwrap()() };
    c.max(watched().done)
}

/// The window's pages, at a GPU address no rig hands out.
unsafe extern "C" fn w_map_phys(_heap: u64, phys: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr() as *mut c_void;
    // SAFETY: the library passes a writable descriptor.
    unsafe { *out = OsalGpuMem { cpu, gpu: phys, phys, size, impl_: cpu } };
    0
}

/// The fence of the last job submitted.
fn last_fence() -> i64 {
    watched().last
}

/// The GPU finishes the job of `fence` and those before it.
fn complete(fence: i64) {
    let mut j = watched();
    j.done = j.done.max(fence);
}

/// The fences waited for inside `f`, and its answer.
fn waits<R>(f: impl FnOnce() -> R) -> (Vec<i64>, R) {
    let n = watched().waits.len();
    let r = f();
    (watched().waits[n..].to_vec(), r)
}

/* ---- the scene --------------------------------------------------------------- */

const SIZE: i32 = 64;
const WINDOW_PHYS: u64 = 0x3000_0000;
/// The last kick submitted when a scene starts, and the kicks it takes at
/// least to be well past the wrap.
const START: u32 = u32::MAX - 4;
const STEPS: usize = 10;

const PLAIN_VS: &str = "attribute vec4 a_position;\nvoid main() { gl_Position = a_position; }\n";
const PLAIN_FS: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.25, 0.5, 0.75, 1.0); }\n";
const SAMPLE_VS: &str = "attribute vec4 a_position;\nvarying vec2 v_coord;\n\
    void main() { v_coord = a_position.xy * 0.5 + 0.5; gl_Position = a_position; }\n";
const SAMPLE_FS: &str = "precision mediump float;\nuniform sampler2D u_tex;\nvarying vec2 v_coord;\n\
    void main() { gl_FragColor = texture2D(u_tex, v_coord); }\n";

static TRIANGLE: [f32; 6] = [-1.0, -1.0, 3.0, -1.0, -1.0, 3.0];

/// A window the application pipelines (its swap waits for the frame before
/// by that frame's kick id) with a current ES 3 context, and two programs.
struct Scene {
    dpy: EGLDisplay,
    surface: EGLSurface,
    ctx: EGLContext,
    plain: GLuint,
    sample: GLuint,
    /* dropped last: the back end goes after the context */
    _base: Base,
}

fn program(vs: &str, fs: &str) -> GLuint {
    // SAFETY: plain GL calls; the strings live for the calls.
    unsafe {
        let p = glCreateProgram();
        for (type_, src) in [(GL_VERTEX_SHADER, vs), (GL_FRAGMENT_SHADER, fs)] {
            let c = CString::new(src).unwrap();
            let s = glCreateShader(type_);
            glShaderSource(s, 1, [c.as_ptr()].as_ptr(), core::ptr::null());
            glCompileShader(s);
            glAttachShader(p, s);
        }
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "link: {:?}", log_lines());
        p
    }
}

/// The scene with every job done and `last` as the last kick submitted.
fn scene(last: u32) -> Scene {
    let base = install();
    let ops = yakogl::osal::ops().expect("the rig's OSAL");
    *watched() = Jobs { base: Some(ops), last: 0, submits: 0, waits: Vec::new(), done: 0 };
    let ops = OsalOps {
        init: Some(w_init),
        submit: Some(w_submit),
        wait: Some(w_wait),
        completed: Some(w_completed),
        map_phys: Some(w_map_phys),
        ..*ops
    };
    // SAFETY: a leaked table under the rig's lock; EGL calls with live
    // handles and EGL_NONE-terminated lists.
    let (dpy, surface, ctx) = unsafe {
        osal_set_ops(Box::leak(Box::new(ops)));
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_eq!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 1, "{:?}", log_lines());
        let list =
            [EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT, EGL_RED_SIZE, 8, EGL_NONE];
        let (mut cfg, mut n): (EGLConfig, _) = (core::ptr::null_mut(), 0);
        assert_eq!(eglChooseConfig(dpy, list.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a window config");
        let mut win = GlesNativeWindow {
            phys: WINDOW_PHYS,
            width: SIZE as u32,
            height: SIZE as u32,
            stride_bytes: SIZE as u32 * 4,
            format: GLES_NATIVE_FORMAT_XRGB8888 | GLES_NATIVE_WINDOW_PIPELINED,
        };
        let surface = eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null());
        assert!(!surface.is_null(), "a window: 0x{:x} {:?}", eglGetError(), log_lines());
        let version = [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), version.as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surface, surface, ctx), 1, "{:?}", log_lines());
        glDisable(GL_DEPTH_TEST);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 8, TRIANGLE.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        (dpy, surface, ctx)
    };
    let (plain, sample) = (program(PLAIN_VS, PLAIN_FS), program(SAMPLE_VS, SAMPLE_FS));
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    set_last_kick(last);
    Scene { dpy, surface, ctx, plain, sample, _base: base }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let none = core::ptr::null_mut();
        // SAFETY: the handles `scene` made, under the rig's lock.
        unsafe {
            eglMakeCurrent(self.dpy, none, none, none);
            eglDestroyContext(self.dpy, self.ctx);
            eglDestroySurface(self.dpy, self.surface);
            eglTerminate(self.dpy);
        }
    }
}

impl Scene {
    /// A clear and a draw into framebuffer `fbo`, of `texture` or plain: the
    /// id of the kick it is in.
    fn draw(&self, fbo: GLuint, texture: Option<GLuint>) -> u32 {
        // SAFETY: plain GL calls on live names.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glViewport(0, 0, SIZE, SIZE);
            glClear(GL_COLOR_BUFFER_BIT);
            glUseProgram(if texture.is_some() { self.sample } else { self.plain });
            glBindTexture(GL_TEXTURE_2D, texture.unwrap_or(0));
            glDrawArrays(GL_TRIANGLES, 0, 3);
            assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        }
        let id = kick_id();
        assert_ne!(id, 0, "0 is no kick");
        assert!(kick_pending(id), "kick {id} is being recorded");
        id
    }

    fn swap(&self) {
        // SAFETY: the live surface, current.
        assert_eq!(unsafe { eglSwapBuffers(self.dpy, self.surface) }, 1, "{:?}", log_lines());
    }

    /// A GL and an EGL fence sync behind what was recorded so far.
    fn syncs(&self) -> (GLsync, EGLSync) {
        // SAFETY: a current context; no attributes.
        unsafe {
            let gl = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
            let egl = eglCreateSync(self.dpy, EGL_SYNC_FENCE as EGLenum, core::ptr::null());
            assert!(!gl.is_null() && !egl.is_null());
            (gl, egl)
        }
    }

    /// Whether the two syncs are signaled: both or neither.
    fn signaled(&self, s: (GLsync, EGLSync)) -> bool {
        let (mut gl, mut egl): (GLint, EGLAttrib) = (0, 0);
        // SAFETY: live syncs and out pointers.
        unsafe {
            glGetSynciv(s.0, GL_SYNC_STATUS, 1, core::ptr::null_mut(), &mut gl);
            assert_eq!(eglGetSyncAttrib(self.dpy, s.1, EGL_SYNC_STATUS, &mut egl), 1);
        }
        let (gl, egl) = (gl as GLenum == GL_SIGNALED, egl == EGL_SIGNALED as EGLAttrib);
        assert_eq!(gl, egl, "the GL and the EGL sync agree");
        gl
    }

    fn delete(&self, s: (GLsync, EGLSync)) {
        // SAFETY: live syncs.
        unsafe {
            glDeleteSync(s.0);
            eglDestroySync(self.dpy, s.1);
        }
    }
}

/* ---- the cases --------------------------------------------------------------- */

/// A pipelined window's swap leaves its own frame running and waits for the
/// frame before, that one alone, at every frame across the wrap.
#[test]
fn a_swap_waits_for_the_frame_before_and_no_other() {
    let s = scene(START);
    let mut frames: Vec<(u32, i64)> = Vec::new();
    for i in 0..STEPS {
        let (waited, id) = waits(|| {
            let id = s.draw(0, None);
            s.swap();
            id
        });
        assert!(!frames.iter().any(|f| f.0 == id), "frame {i}: id {id} is a kick's already");
        assert!(kick_pending(id), "frame {i}: kick {id} runs");
        for f in &frames {
            assert!(!kick_pending(f.0), "frame {i}: kick {} has finished", f.0);
        }
        /* the first swap has no frame before it */
        assert_eq!(waited, frames.last().map(|f| f.1).into_iter().collect::<Vec<_>>(), "frame {i}, kick {id}");
        frames.push((id, last_fence()));
    }
    assert!(frames[0].0 > frames[STEPS - 1].0, "the ids wrapped: {frames:?}");
}

/// A sync is unsignaled while its job runs and signaled once it finished,
/// with no wait; a client wait takes the sync's own job and submits nothing.
#[test]
fn a_sync_follows_its_own_job() {
    let s = scene(START);
    let mut old = None;
    for i in 0..STEPS {
        let id = s.draw(0, None);
        let sync = s.syncs();
        let fence = last_fence();
        assert!(kick_pending(id), "step {i}: kick {id} runs");
        assert!(!s.signaled(sync), "step {i}: the sync of kick {id}, which runs");
        if let Some(o) = old.take() {
            assert!(s.signaled(o), "step {i}: the sync of the job before, which finished");
            s.delete(o);
        }
        let submits = watched().submits;
        if i % 2 == 0 {
            complete(fence);
            let (waited, signaled) = waits(|| s.signaled(sync));
            assert!(signaled && waited.is_empty(), "step {i}: kick {id} finished");
        } else {
            // SAFETY: live syncs.
            let (waited, rc) = waits(|| unsafe {
                if i % 4 == 1 {
                    eglClientWaitSync(s.dpy, sync.1, 0, EGL_FOREVER) as GLenum == EGL_CONDITION_SATISFIED as GLenum
                } else {
                    glClientWaitSync(sync.0, 0, u64::MAX) == GL_CONDITION_SATISFIED
                }
            });
            assert!(rc, "step {i}");
            /* the 4.2 table also takes back the job before, finished above */
            assert_eq!(waited.last(), Some(&fence), "step {i}: the wait for kick {id}");
            assert!(waited.iter().all(|&f| f <= fence), "step {i}: no later job: {waited:?}");
            assert!(s.signaled(sync), "step {i}");
        }
        assert!(!kick_pending(id), "step {i}: kick {id} finished");
        assert_eq!(watched().submits, submits, "step {i}: nothing submitted");
        old = Some(sync);
    }
}

/// A sync made with nothing recorded since the last submit stands for the
/// last job submitted, whatever its id: `kick_id() - 1` is not "no kick"
/// when that job is the last before the wrap.
#[test]
fn a_sync_with_nothing_recorded_is_the_last_jobs() {
    let s = scene(START);
    for i in 0..STEPS {
        let id = s.draw(0, None);
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        let sync = s.syncs();
        assert!(!s.signaled(sync), "step {i}: kick {id} runs");
        complete(last_fence());
        assert!(s.signaled(sync), "step {i}: kick {id} finished");
        s.delete(sync);
    }
}

/// An id any number of kicks old is a finished one: nothing to wait for and
/// nothing submitted.
#[test]
fn an_old_id_is_not_pending() {
    let s = scene(7);
    let open = s.draw(0, None);
    let submits = watched().submits;
    for old in [7, 1, u32::MAX, u32::MAX - 1, 0x8000_0008, 0x8000_0007, 0x7fff_ffff, 100] {
        assert!(!kick_pending(old), "{old}, the last kick submitted being 7");
        assert_eq!(waits(|| wait_kick(old)), (vec![], Some(0)), "{old}");
    }
    assert!(kick_pending(open));
    assert_eq!(watched().submits, submits, "the open job is still open");
}

/// A texture of `SIZE` x `SIZE` texels.
fn texture() -> GLuint {
    let mut tex = 0;
    let texels = vec![0x40u8; (SIZE * SIZE * 4) as usize];
    // SAFETY: plain GL calls with a live out pointer and texels of the size named.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        let p = texels.as_ptr() as *const c_void;
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, SIZE, SIZE, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    tex
}

/// A texture rendered by a job still running: that job is waited for before
/// the draw that samples the texture takes its copy.
#[test]
fn a_sampled_render_finishes_before_its_copy_is_made() {
    let s = scene(START);
    for i in 0..STEPS {
        let tex = texture();
        let mut fbo = 0;
        // SAFETY: plain GL calls with a live out pointer.
        unsafe {
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
        }
        let render = s.draw(fbo, None);
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        let fence = last_fence();
        assert!(kick_pending(render), "step {i}: the render, kick {render}, runs");
        let (waited, id) = waits(|| s.draw(0, Some(tex)));
        assert!(waited.contains(&fence), "step {i}: kick {id} samples what kick {render} rendered: {waited:?}");
        assert!(!kick_pending(render), "step {i}: kick {render} finished");
        // SAFETY: plain GL calls on live names.
        unsafe {
            glFinish();
            glDeleteFramebuffers(1, &fbo);
            glDeleteTextures(1, &tex);
        }
    }
}

/// Two jobs outstanding (the 4.2 table alone keeps two): a wait for the
/// older leaves the newer running.
#[cfg(not(feature = "gpu-v3d71"))]
#[test]
fn a_wait_for_the_older_of_two_jobs_leaves_the_newer() {
    for last in [u32::MAX - 3, u32::MAX - 2, u32::MAX - 1, u32::MAX, 5] {
        let s = scene(last);
        let a = s.draw(0, None);
        let (sync_a, fence_a) = (s.syncs(), last_fence());
        let b = s.draw(0, None);
        let (sync_b, fence_b) = (s.syncs(), last_fence());
        assert!(fence_a < fence_b && kick_pending(a) && kick_pending(b), "kicks {a} and {b} run");
        // SAFETY: a live sync.
        let (waited, rc) = waits(|| unsafe { glClientWaitSync(sync_a.0, 0, u64::MAX) });
        assert_eq!((waited, rc), (vec![fence_a], GL_CONDITION_SATISFIED), "the wait for kick {a}");
        assert!(s.signaled(sync_a) && !s.signaled(sync_b), "kick {a} finished, {b} runs");
        assert!(!kick_pending(a) && kick_pending(b));
        let c = s.draw(0, None);
        assert!(!kick_pending(a) && kick_pending(b), "kick {c} is open, {b} runs");
        complete(fence_b);
        assert!(s.signaled(sync_b) && !kick_pending(b) && kick_pending(c), "{b} finished, {c} is open");
        s.delete(sync_a);
        s.delete(sync_b);
    }
}

/// A kept tiled copy whose sampling job finished is idle and takes a partial
/// update in place; one a running job samples does not (`copy_busy`).
#[cfg(not(feature = "gpu-v3d71"))]
#[test]
fn a_tiled_copy_is_busy_while_its_last_job_runs() {
    use yakogl::v3d::backend::v3d_tex_patches;
    let s = scene(START);
    let tex = texture();
    let texels = [0x80u8; 8 * 8 * 4];
    let update = || {
        let n = v3d_tex_patches();
        // SAFETY: plain GL calls; the box's texels.
        unsafe {
            glBindTexture(GL_TEXTURE_2D, tex);
            let p = texels.as_ptr() as *const c_void;
            glTexSubImage2D(GL_TEXTURE_2D, 0, 8, 8, 8, 8, GL_RGBA, GL_UNSIGNED_BYTE, p);
            assert_eq!(glGetError(), GL_NO_ERROR);
        }
        let m = v3d_tex_patches();
        (m.0 - n.0, m.1 - n.1)
    };
    for i in 0..STEPS {
        let id = s.draw(0, Some(tex));
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        /* an unrelated job or two, so the id of the last sampling job is on
         * the other side of the wrap for a while */
        s.draw(0, None);
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        assert_eq!(update(), (1, 0), "step {i}: kick {id} sampled the copy last, and finished");
    }
}
