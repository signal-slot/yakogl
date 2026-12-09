// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Pi 4's nine dEQP-GLES3 `texture.units` Fails (plan #428 item
//! fix-tex-units; consoles tools/cts/log/2026-11-pi4-gles3-02a2ed23-aborts-b/
//! T14 (8) and T14a1 (1), every one "Image comparison failed"):
//! 2_units.mixed.5, 4_units.mixed.{5,7}, 8_units.mixed.{5,7},
//! 8_units.only_2d.7, 8_units.only_2d_array.7, 8_units.only_3d.7 and
//! 8_units.only_cube.2. HOST-ONLY: nothing here ran on a board.
//!
//! The cases draw with 2, 4 or 8 units at once, but the unit count is not
//! the cause. es3fTextureUnitTests.cpp draws each case's textures from
//! `de::Random(deUint32Hash(case index))`: a sized format of 49, wrap modes,
//! filters and grid colours. [`plan`] ports that generator. Every failing
//! case, and no passing one, has a GL_RGBA32F texture whose grid holds a
//! channel past the half maximum 65504. dEQP fills a float texture over
//! +-1e5 (tcuTextureUtil's float channel range) from the 8-bit grid
//! colours, so a colour byte past 209 or under 46 gives one. The GL core
//! held GL_RGBA32F as RGBA16F halves on the V3D (`sized_format` /
//! `rgba32f_own_class`, src/gl/texture.rs), so those texels became
//! infinities. The same root cause as fix-tex-spec's 25 texture.format /
//! texture.specification rows (tests/es3_tex_spec_pi4_v3d.rs), and the same
//! fix: the V3D takes the RGBA32F class for the name. The cases with a
//! GL_RGBA32F texture whose grid stays inside the halves (all_units.only_2d.5,
//! 8_units.mixed.6, ... peaking at 65490) pass on the board, and the filter
//! does not matter (all_units.mixed.4 fails with NEAREST_MIPMAP_NEAREST).
//!
//! What the tests check:
//!
//! * (a) [`plan`] reproduces the board: of the 200 cases (2, 4, 8 and all
//!   16 units), the ones with a GL_RGBA32F texel past 65504 are exactly the
//!   nine mustpass Fails plus the six all_units Fails of the same consoles
//!   (all_units is outside the mustpass) and all_units.only_cube.2, which no
//!   image ran.
//! * (b) each of the nine cases, drawn through the real V3D back end with the
//!   job builder stood in for (the rig of tests/es3_tex_words_multiunit_v3d.rs,
//!   with the real driver/src/v3d/v3d_tex.c): the GL_RGBA32F texture with
//!   dEQP's own grid colours and its whole chain, on every unit the case puts
//!   it on, and every other unit an RGBA8 stand-in of the case's target
//!   (those formats pass on the board in the cases without GL_RGBA32F). The
//!   fragment shader is dEQP's (a sampler, a mat4 and two vec4 uniforms per
//!   unit). Per sampler slot: one record, whose texture state is TMU type
//!   RGBA32F on a GL_RGBA32F unit and RGBA8 on the others, the slot's TMU
//!   Config P1 word asks for the 32-bit output exactly on the GL_RGBA32F
//!   units, and the first texel of the GL_RGBA32F image (level 0, layer or
//!   face 0, grid colour A) is the uploaded floats bit for bit, not
//!   infinities.
//!
//! What it does not show: the picture the TMU makes (the board verdict is
//! plan #428 step 3, on the reTerminal).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_tex_units_pi4_v3d
//! ```
#![cfg(all(
    feature = "shaderc-online",
    feature = "gpu-v3d",
    feature = "host-test",
    not(feature = "gpu-v3d71"),
    not(feature = "report-es2")
))]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::yakogl_backend_v3d;
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- the job builder: records each draw's sampler bindings ---- */

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// The FS and the VS sampler bindings of every draw handed to the job
/// builder.
type Bindings = (Vec<V3dJobTmu>, Vec<V3dJobTmu>, Vec<(u32, u32)>);
static DRAWS: Mutex<Vec<Bindings>> = Mutex::new(Vec::new());

fn log_lines() -> Vec<String> {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn draws() -> Vec<Bindings> {
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// `n` records at `p`, or none.
fn records(p: *const V3dJobTmu, n: u32) -> Vec<V3dJobTmu> {
    if p.is_null() || n == 0 {
        Vec::new()
    } else {
        // SAFETY: the draw's `n` records, live for the call.
        unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec()
    }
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
    t.width != 0 && t.height != 0
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes its live job and a draw whose pointers live for the call.
    let d = unsafe { &*d };
    // SAFETY: the draw's FS program, live for the call.
    let fs = unsafe { &*d.fs };
    let uni = if fs.uniforms.is_null() {
        Vec::new()
    } else {
        // SAFETY: the program's stream of num_uniforms words.
        unsafe { std::slice::from_raw_parts(fs.uniforms, fs.num_uniforms as usize) }
            .iter()
            .map(|u| (u.contents, u.data))
            .collect()
    };
    let b = (records(d.tmu, d.num_tmu), records(d.vs_tmu, d.num_vs_tmu), uni);
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).push(b);
    // SAFETY: the backend passes its live job.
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_tex_units_pi4_v3d");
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
        OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_TILED_BUDGET, OSAL_QUERY_V3D_VPM_BYTES,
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
    /* driver/samples/zephyr/deqp/texture-2048.conf's
     * CONFIG_YAKOGL_V3D_TILED_COPIES_BYTES, which the images T14 and T14a1
     * ran with (eight 256x256 cubes do not fit the default 8 MiB) */
    if what == OSAL_QUERY_V3D_TILED_BUDGET && out_sz == 4 {
        // SAFETY: a u32 out-parameter.
        unsafe { *(out as *mut u32) = 32 << 20 };
        return 0;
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
/// each starts with nothing recorded and nothing pending. The lock also
/// serialises the interpreter's own compiles with the GL core's.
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
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    g
}

/* ---- helpers ---- */

use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::texture::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};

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
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

/// The plain vertex shader of the fragment cases.
const VS: &str = "#version 300 es\nlayout(location = 0) in highp vec4 a_pos;\nout highp vec4 v;\n\
                  void main() { v = a_pos; gl_Position = a_pos; }\n";

/// A program of `vs` + `fs`, made current; each `(name, unit)` of `units`
/// is set as a sampler uniform.
fn program_units(vs: &str, fs: &str, units: &[(&str, i32)]) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls; NUL-terminated names.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{vs}{fs} did not link");
        glUseProgram(p);
        for (name, unit) in units {
            let n = CString::new(*name).unwrap();
            let loc = glGetUniformLocation(p, n.as_ptr());
            assert!(loc >= 0, "uniform {name} is active");
            glUniform1i(loc, *unit);
        }
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// A full-screen triangle into the default framebuffer: the GL error it
/// raises.
fn draw_triangle() -> GLenum {
    static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
    // SAFETY: TRI is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
    err()
}

/* ---- dEQP's case generator (es3fTextureUnitTests.cpp, deRandom.c) ---- */

/// `de::Random`: deRandom's xorshift128.
struct Rnd {
    x: u32,
    y: u32,
    z: u32,
    w: u32,
}

impl Rnd {
    /// `deRandom_init`.
    fn new(seed: u32) -> Rnd {
        Rnd {
            x: (seed as i32).wrapping_neg() as u32 ^ 123456789,
            y: 362436069u32.wrapping_mul(seed),
            z: 521288629 ^ (seed >> 7),
            w: 88675123 ^ (seed << 3),
        }
    }

    /// `deRandom_getUint32`.
    fn u32(&mut self) -> u32 {
        let w = self.w;
        let t = self.x ^ (self.x << 11);
        (self.x, self.y, self.z) = (self.y, self.z, w);
        self.w = (w ^ (w >> 19)) ^ (t ^ (t >> 8));
        self.w
    }

    /// `deRandom_getFloat`: [0, 1).
    fn float(&mut self) -> f32 {
        (self.u32() & 0x0fff_ffff) as f32 / 0x1000_0000 as f32
    }

    /// `de::Random::getInt(min, max)`, inclusive.
    fn int(&mut self, min: i32, max: i32) -> i32 {
        min + (self.u32() % (max - min + 1) as u32) as i32
    }
}

/// `deUint32Hash` (deInt32Hash): the case's seed from its index.
fn hash(a: u32) -> u32 {
    let mut k = (a ^ 61) ^ (a >> 16);
    k = k.wrapping_add(k << 3);
    k ^= k >> 4;
    k = k.wrapping_mul(0x27d4_eb2d);
    k ^ (k >> 15)
}

/// `s_testSizedInternalFormats`, in dEQP's order: only the index of
/// GL_RGBA32F (0) and which formats are filterable matter here (they decide
/// how many numbers each texture draws).
const FORMATS: [GLenum; 49] = [
    GL_RGBA32F,
    GL_RGBA32I,
    GL_RGBA32UI,
    GL_RGBA16F,
    GL_RGBA16I,
    GL_RGBA16UI,
    GL_RGBA8,
    GL_RGBA8I,
    GL_RGBA8UI,
    GL_SRGB8_ALPHA8,
    GL_RGB10_A2,
    GL_RGB10_A2UI,
    GL_RGBA4,
    GL_RGB5_A1,
    GL_RGBA8_SNORM,
    GL_RGB8,
    GL_RGB565,
    GL_R11F_G11F_B10F,
    GL_RGB32F,
    GL_RGB32I,
    GL_RGB32UI,
    GL_RGB16F,
    GL_RGB16I,
    GL_RGB16UI,
    GL_RGB8_SNORM,
    GL_RGB8I,
    GL_RGB8UI,
    GL_SRGB8,
    GL_RGB9_E5,
    GL_RG32F,
    GL_RG32I,
    GL_RG32UI,
    GL_RG16F,
    GL_RG16I,
    GL_RG16UI,
    GL_RG8,
    GL_RG8I,
    GL_RG8UI,
    GL_RG8_SNORM,
    GL_R32F,
    GL_R32I,
    GL_R32UI,
    GL_R16F,
    GL_R16I,
    GL_R16UI,
    GL_R8,
    GL_R8I,
    GL_R8UI,
    GL_R8_SNORM,
];

/// `glu::isGLInternalColorFormatFilterable`: not the integer and not the
/// 32-bit float formats.
fn filterable(f: GLenum) -> bool {
    !matches!(
        f,
        GL_RGBA32F
            | GL_RGB32F
            | GL_RG32F
            | GL_R32F
            | GL_RGBA32I
            | GL_RGBA32UI
            | GL_RGBA16I
            | GL_RGBA16UI
            | GL_RGBA8I
            | GL_RGBA8UI
            | GL_RGB10_A2UI
            | GL_RGB32I
            | GL_RGB32UI
            | GL_RGB16I
            | GL_RGB16UI
            | GL_RGB8I
            | GL_RGB8UI
            | GL_RG32I
            | GL_RG32UI
            | GL_RG16I
            | GL_RG16UI
            | GL_RG8I
            | GL_RG8UI
            | GL_R32I
            | GL_R32UI
            | GL_R16I
            | GL_R16UI
            | GL_R8I
            | GL_R8UI
    )
}

/// The case types, dEQP's `CaseType` order (only_2d .. mixed).
const CASE_TYPES: [&str; 5] = ["only_2d", "only_cube", "only_2d_array", "only_3d", "mixed"];
/// The targets of `texType` 0..3.
const TARGETS: [GLenum; 4] = [GL_TEXTURE_2D, GL_TEXTURE_CUBE_MAP, GL_TEXTURE_2D_ARRAY, GL_TEXTURE_3D];

/// One texture of a case.
#[derive(Clone, Debug)]
struct Tex {
    target: GLenum,
    format: GLenum,
    min_filter: GLenum,
    /// The 24-bit RGB of grid colour A per face (one for a 2D, array or 3D
    /// texture, six for a cube); colour B is its complement, alpha 0xff.
    rgb: Vec<u32>,
}

/// A case: its textures and, per unit, the texture on it.
#[derive(Debug)]
struct Case {
    textures: Vec<Tex>,
    units: Vec<usize>,
}

/// `TextureUnitCase::init` of case `index` of `case_type` with `units` units.
fn plan(units: usize, case_type: usize, index: u32) -> Case {
    const MIN: [GLenum; 6] = [
        GL_NEAREST,
        GL_LINEAR,
        GL_NEAREST_MIPMAP_NEAREST,
        GL_LINEAR_MIPMAP_NEAREST,
        GL_NEAREST_MIPMAP_LINEAR,
        GL_LINEAR_MIPMAP_LINEAR,
    ];
    let mut r = Rnd::new(hash(index));
    let n = units as i32;
    let count = if r.float() < 0.7 { n } else { r.int((n - 2).max(1), n) } as usize;
    let mut textures = Vec::new();
    for _ in 0..count {
        let ty = if case_type == 4 { r.int(0, 3) as usize } else { case_type };
        let format = FORMATS[r.int(0, FORMATS.len() as i32 - 1) as usize];
        let f = filterable(format);
        for _ in 0..3 {
            r.int(0, 2); /* wrap s, t, r */
        }
        if f {
            r.int(0, 1); /* mag filter */
        }
        /* every size is a power of two: mipmaps */
        let min_filter =
            if f { MIN[r.int(0, 5) as usize] } else { [GL_NEAREST, GL_NEAREST_MIPMAP_NEAREST][r.int(0, 1) as usize] };
        let faces = if ty == 1 { 6 } else { 1 };
        let rgb = (0..faces).map(|_| r.u32() & 0x00ff_ffff).collect();
        textures.push(Tex { target: TARGETS[ty], format, min_filter, rgb });
    }
    let mut on: Vec<usize> = (0..count).collect();
    while on.len() < units {
        on.push(r.int(0, count as i32 - 1) as usize);
    }
    for i in (1..units).rev() {
        let j = r.int(0, i as i32) as usize;
        on.swap(i, j);
    }
    Case { textures, units: on }
}

/// dEQP's value of 8-bit colour channel `c` in a float texture
/// (`tcu::RGBA::toVec() * cScale + cBias`, the float range -1e5 .. 1e5).
fn float_of(c: u32) -> f32 {
    (c as f32 / 255.0) * 200_000.0 + -100_000.0
}

/// The four floats of grid colour A (`b` false) or B of `rgb`.
fn colour(rgb: u32, b: bool) -> [f32; 4] {
    let rgb = if b { !rgb & 0x00ff_ffff } else { rgb };
    [float_of(rgb & 0xff), float_of((rgb >> 8) & 0xff), float_of(rgb >> 16), float_of(0xff)]
}

/// Does `t` hold a texel a half cannot (a colour channel past 65504)?
fn past_halves(t: &Tex) -> bool {
    t.format == GL_RGBA32F
        && t.rgb.iter().any(|&c| [false, true].iter().any(|&b| colour(c, b)[..3].iter().any(|v| v.abs() > 65504.0)))
}

/// The case's name under dEQP-GLES3.functional.texture.units.
fn name(units: usize, case_type: usize, index: u32) -> String {
    let count = if units == 16 { "all".to_string() } else { units.to_string() };
    format!("{count}_units.{}.{index}", CASE_TYPES[case_type])
}

/// The Pi 4's texture.units Fails at 02a2ed23 (T14, T14a1): the nine in
/// the mustpass (docs/es3/pi4-gles3-fails.tsv) ...
const MUSTPASS_FAILS: [&str; 9] = [
    "2_units.mixed.5",
    "4_units.mixed.5",
    "4_units.mixed.7",
    "8_units.mixed.5",
    "8_units.mixed.7",
    "8_units.only_2d.7",
    "8_units.only_2d_array.7",
    "8_units.only_3d.7",
    "8_units.only_cube.2",
];
/// ... and the six all_units ones the same consoles show (outside the
/// mustpass), plus all_units.only_cube.2, which has the cause too but no
/// board result: no image ran all_units.only_cube beyond .0 (T14aa1).
const ALL_UNITS_FAILS: [&str; 7] = [
    "all_units.mixed.4",
    "all_units.mixed.5",
    "all_units.mixed.7",
    "all_units.only_2d.7",
    "all_units.only_2d_array.7",
    "all_units.only_3d.7",
    "all_units.only_cube.2",
];

/// (a) The generator puts a GL_RGBA32F texel past the halves into exactly
/// the cases that fail on the board: the cause covers all of them, and no
/// passing case has it.
#[test]
fn the_failing_cases_are_the_ones_with_an_rgba32f_texel_past_the_halves() {
    let _g = rig();
    let mut max = 0;
    // SAFETY: a plain GL query into a local.
    unsafe { glGetIntegerv(GL_MAX_TEXTURE_IMAGE_UNITS, &mut max) };
    assert_eq!(max, 16, "all_units is 16 units on the V3D");
    let mut got = Vec::new();
    let mut inside = Vec::new();
    for units in [2, 4, 8, 16] {
        for ct in 0..5 {
            for index in 0..10 {
                let c = plan(units, ct, index);
                if c.textures.iter().any(past_halves) {
                    got.push(name(units, ct, index));
                } else if c.textures.iter().any(|t| t.format == GL_RGBA32F) {
                    inside.push(name(units, ct, index));
                }
            }
        }
    }
    let mut want: Vec<String> = MUSTPASS_FAILS.iter().chain(ALL_UNITS_FAILS.iter()).map(|s| s.to_string()).collect();
    want.sort();
    got.sort();
    assert_eq!(got, want, "the cases with a GL_RGBA32F texel past 65504 are the board's Fails");
    /* the GL_RGBA32F cases whose grid fits the halves pass on the board */
    assert_eq!(
        inside,
        [
            "8_units.mixed.6",
            "all_units.only_2d.5",
            "all_units.only_2d_array.5",
            "all_units.only_3d.5",
            "all_units.mixed.6"
        ],
        "GL_RGBA32F inside the halves"
    );
}

/* ---- (b) the nine cases through the V3D back end ---- */

/// `n` bytes of V3D memory at `gpu`, from the platform's allocations.
fn mem(gpu: u32, n: usize) -> Vec<u8> {
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=u64::from(gpu)).next_back().expect("an allocation holds the address");
        let off = (u64::from(gpu) - base) as usize;
        assert!(off + n <= a.size, "{n} bytes at {gpu:#x} inside the allocation");
        // SAFETY: inside the allocation (checked above).
        unsafe { std::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), n) }.to_vec()
    })
}

/// dEQP's sizes: (width, height, depth or layers) of a `target` texture.
fn deqp_size(target: GLenum) -> (i32, i32, i32) {
    match target {
        GL_TEXTURE_2D => (128, 128, 1),
        GL_TEXTURE_CUBE_MAP => (256, 256, 1),
        GL_TEXTURE_2D_ARRAY => (64, 64, 4),
        _ => (32, 32, 32),
    }
}

/// Level `level` of `t`'s face (or its only image) `face`: dEQP's grid of
/// colours A and B, cells of `8 >> level` texels (at least 1), as floats.
fn grid(t: &Tex, face: usize, w: i32, h: i32, d: i32, level: u32) -> Vec<f32> {
    let cell = (8 >> level).max(1);
    let (a, b) = (colour(t.rgb[face], false), colour(t.rgb[face], true));
    let mut out = Vec::with_capacity((w * h * d * 4) as usize);
    for z in 0..d {
        for y in 0..h {
            for x in 0..w {
                /* tcu::fillWithGrid: (x / cell + y / cell + z / cell) odd is B */
                out.extend_from_slice(if (x / cell + y / cell + z / cell) % 2 == 0 { &a } else { &b });
            }
        }
    }
    out
}

/// Upload `t` as dEQP does: every level of its chain (a 2D array's levels
/// keep their 4 layers, a 3D texture's shrink), its own min filter, mag
/// NEAREST. A GL_RGBA32F texture takes dEQP's grid; any other is an RGBA8
/// stand-in of level 0 alone (NEAREST).
fn upload(t: &Tex) -> GLuint {
    let mut name = 0;
    let (w0, h0, d0) = deqp_size(t.target);
    let rgba32f = t.format == GL_RGBA32F;
    // SAFETY: plain GL calls; every image holds w x h x d texels of the
    // format the call names.
    unsafe {
        glGenTextures(1, &mut name);
        glBindTexture(t.target, name);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        let min = if rgba32f { t.min_filter } else { GL_NEAREST };
        glTexParameteri(t.target, GL_TEXTURE_MIN_FILTER, min as GLint);
        glTexParameteri(t.target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        let levels = if rgba32f { 32 - (w0.max(h0).max(d0) as u32).leading_zeros() } else { 1 };
        for level in 0..levels {
            let (w, h) = ((w0 >> level).max(1), (h0 >> level).max(1));
            let d = match t.target {
                GL_TEXTURE_3D => (d0 >> level).max(1),
                GL_TEXTURE_2D_ARRAY => d0,
                _ => 1,
            };
            let faces = if t.target == GL_TEXTURE_CUBE_MAP { 6 } else { 1 };
            for face in 0..faces {
                let texels = if rgba32f { grid(t, face, w, h, d, level) } else { Vec::new() };
                let bytes = vec![0x80u8; (w * h * d * 4) as usize];
                let (ifmt, ty, data): (GLenum, GLenum, *const c_void) = if rgba32f {
                    (GL_RGBA32F, GL_FLOAT, texels.as_ptr() as *const c_void)
                } else {
                    (GL_RGBA8, GL_UNSIGNED_BYTE, bytes.as_ptr() as *const c_void)
                };
                match t.target {
                    GL_TEXTURE_2D | GL_TEXTURE_CUBE_MAP => {
                        let target = if t.target == GL_TEXTURE_2D {
                            GL_TEXTURE_2D
                        } else {
                            GL_TEXTURE_CUBE_MAP_POSITIVE_X + face as GLenum
                        };
                        glTexImage2D(target, level as GLint, ifmt as GLint, w, h, 0, GL_RGBA, ty, data);
                    }
                    _ => glTexImage3D(t.target, level as GLint, ifmt as GLint, w, h, d, 0, GL_RGBA, ty, data),
                }
            }
        }
    }
    assert_eq!(err(), GL_NO_ERROR, "the {:#x} texture: {:?}", t.target, log_lines());
    name
}

/// dEQP's fragment shader (generateMultiTexFragmentShader) for the case's
/// unit targets, every sampler a float one (GL_RGBA32F and the RGBA8
/// stand-ins), its coordinate from the plain vertex shader's `v`.
fn units_fs(targets: &[GLenum]) -> String {
    let n = targets.len();
    let (mut samplers, mut mats, mut scales, mut biases, mut lookups) =
        (String::new(), String::new(), String::new(), String::new(), String::new());
    for (i, &t) in targets.iter().enumerate() {
        let ty = match t {
            GL_TEXTURE_2D => "sampler2D",
            GL_TEXTURE_CUBE_MAP => "samplerCube",
            GL_TEXTURE_2D_ARRAY => "sampler2DArray",
            _ => "sampler3D",
        };
        samplers += &format!("uniform highp {ty} u_sampler{i};\n");
        mats += &format!("uniform highp mat4 u_trans{i};\n");
        scales += &format!("uniform highp vec4 u_texScale{i};\n");
        biases += &format!("uniform highp vec4 u_texBias{i};\n");
        let coord = format!("u_trans{i}*vec4(v.xy, 1.0, 1.0)");
        let coord = if t == GL_TEXTURE_2D { format!("vec2({coord})") } else { format!("vec3({coord})") };
        lookups +=
            &format!("\tcolor += (1.0/{n}.0)*(vec4(texture(u_sampler{i}, {coord}))*u_texScale{i} + u_texBias{i});\n");
    }
    format!(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\n{samplers}{mats}{scales}{biases}\
         in highp vec4 v;\n\nvoid main (void)\n{{\n    mediump vec4 color = vec4(0.0);\n{lookups}    o_color = color;\n}}\n"
    )
}

/// Bits `lo..=hi` of a little-endian record.
fn bits(rec: &[u8], lo: u32, hi: u32) -> u32 {
    (lo..=hi).fold(0, |v, b| v | (u32::from(rec[(b / 8) as usize] >> (b % 8)) & 1) << (b - lo))
}

/// Draw case `units` x `case_type` #`index` and check every sampler slot.
fn check_case(units: usize, case_type: usize, index: u32) {
    let at = name(units, case_type, index);
    let c = plan(units, case_type, index);
    let names: Vec<GLuint> = c.textures.iter().map(upload).collect();
    let targets: Vec<GLenum> = c.units.iter().map(|&t| c.textures[t].target).collect();
    // SAFETY: plain GL calls; the names are live.
    unsafe {
        for (u, &t) in c.units.iter().enumerate() {
            glActiveTexture(GL_TEXTURE0 + u as GLenum);
            glBindTexture(c.textures[t].target, names[t]);
        }
        glActiveTexture(GL_TEXTURE0);
    }
    let slots: Vec<(String, i32)> = (0..units).map(|u| (format!("u_sampler{u}"), u as i32)).collect();
    let slot_refs: Vec<(&str, i32)> = slots.iter().map(|(s, u)| (s.as_str(), *u)).collect();
    let p = program_units(VS, &units_fs(&targets), &slot_refs);
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    assert_eq!(draw_triangle(), GL_NO_ERROR, "{at}: the draw is accepted: {:?}", log_lines());
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let d = draws();
    assert_eq!(d.len(), 1, "{at}: one draw reached the job builder: {:?}", log_lines());
    let (fs, vs, uniforms) = &d[0];
    assert!(vs.is_empty(), "{at}: no vertex-stage unit");
    assert_eq!(fs.len(), units, "{at}: one record per sampler slot: {fs:?}");
    for (slot, &t) in c.units.iter().enumerate() {
        let tex = &c.textures[t];
        let rgba32f = tex.format == GL_RGBA32F;
        let r = fs.iter().find(|r| r.unit == slot as u32).unwrap_or_else(|| panic!("{at}: slot {slot} bound: {fs:?}"));
        let state = mem(r.tex_state, V3D_TEX_STATE_BYTES);
        /* TEXTURE_SHADER_STATE (V3D 4.2): Texture Type at bits 100..106 */
        let ty = bits(&state, 100, 106);
        let want = if rgba32f { V3D_TEXTURE_DATA_FORMAT_RGBA32F } else { V3D_TEXTURE_DATA_FORMAT_RGBA8 };
        assert_eq!(ty, want, "{at}: slot {slot} ({:#x}, format {:#x}): TMU type", tex.target, tex.format);
        /* the slot's TMU Config P1 word: bit 0, the 32-bit output */
        let p1: Vec<u32> = uniforms
            .iter()
            .filter(|&&(k, data)| k == V3D_QUNIFORM_TMU_CONFIG_P1 && data >> 24 == slot as u32)
            .map(|&(_, data)| data)
            .collect();
        assert!(!p1.is_empty(), "{at}: slot {slot} is looked up: {uniforms:?}");
        assert!(
            p1.iter().all(|&data| (data & 1 != 0) == rgba32f),
            "{at}: slot {slot}: the 32-bit TMU output exactly for GL_RGBA32F: {p1:x?}"
        );
        if rgba32f {
            assert_eq!(tex.min_filter, GL_NEAREST, "{at}: the case's GL_RGBA32F texture has no mip filter");
            /* one level sampled (no mip filter): level 0 at the image's
             * start, its first texel grid colour A of layer / face 0 */
            let base = u32::from_le_bytes([state[0], state[1], state[2], state[3]]) & !0x3f;
            let texel = mem(base, 16);
            let want: Vec<u8> = colour(tex.rgb[0], false).iter().flat_map(|f| f.to_le_bytes()).collect();
            assert_eq!(
                texel,
                want,
                "{at}: slot {slot}: the first texel is dEQP's floats {:?}",
                colour(tex.rgb[0], false)
            );
        }
    }
    // SAFETY: names made above.
    unsafe {
        glDeleteProgram(p);
        glDeleteTextures(names.len() as GLsizei, names.as_ptr());
    }
}

/// (b) 2_units.mixed.5: the GL_RGBA32F cube on unit 1, a 3D texture on 0.
#[test]
fn two_units_mixed_5() {
    let _g = rig();
    check_case(2, 4, 5);
}

/// (b) 4_units.mixed.5 and .7: the GL_RGBA32F cube on three units of four,
/// or beside a GL_RGBA32UI cube.
#[test]
fn four_units_mixed_5_and_7() {
    let _g = rig();
    check_case(4, 4, 5);
    check_case(4, 4, 7);
}

/// (b) 8_units.mixed.5 and .7: all four targets in one draw.
#[test]
fn eight_units_mixed_5_and_7() {
    let _g = rig();
    check_case(8, 4, 5);
    check_case(8, 4, 7);
}

/// (b) 8_units.only_2d.7, only_2d_array.7 and only_3d.7: the same seed, the
/// GL_RGBA32F texture on unit 7 of eight in each target.
#[test]
fn eight_units_only_2d_2d_array_3d_7() {
    let _g = rig();
    for ct in [0, 2, 3] {
        check_case(8, ct, 7);
    }
}

/// (b) 8_units.only_cube.2: eight cubes, the GL_RGBA32F one on unit 5.
#[test]
fn eight_units_only_cube_2() {
    let _g = rig();
    check_case(8, 1, 2);
}
