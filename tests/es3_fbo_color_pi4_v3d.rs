// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D (Raspberry Pi 4): dEQP-GLES3 `fbo.color` R and RG integer textures
//! (plan #428 item fix-fbo-color). HOST-ONLY.
//!
//! The Pi 4 run of 87881c78 (image FB3,
//! tools/cts/log/2026-11-pi4-gles3-87881c78-fbo/FB3.console.txt) failed 48
//! cases `fbo.color.{tex2d,texcube,tex2darray,tex3d}.{r,rg}{8,16,32}{i,ui}`
//! with "Image comparison failed", and passed the same twelve formats in
//! `color.clear`, `repeated_clear.{blit,sample}.tex2d` and the four RGBA
//! integer formats in all four groups.
//!
//! The cause. The GL core holds GL_R8I .. GL_RG32UI in the four-channel
//! integer class of the same width and sign (R8I in RGBA8I, RG32UI in
//! RGBA32UI), and the V3D draws such a texture as that class's surface with
//! the format's channels as the write mask (`WIDE_INT_RT`). The case's
//! texture is made with glTexImage*(..., NULL), which leaves the store 0,
//! and is drawn into (an `ivec4` / `uvec4` output under that mask), so its
//! alpha lane stays 0. The case then samples it to the window with an
//! `isampler*` / `usampler*` and dEQP's lookup scale of 1 for an absent
//! channel: the TMU read the store's (r, 0, 0, 0) where ES 3.0.6 3.8.15
//! and table 3.24 give (r, 0, 0, 1). The `clear` and `repeated_clear` cases
//! pass because a clear writes 0, 0, 1 into the absent channels
//! (`NARROW_INT_CLEAR`). The PowerVR had the same defect and fix
//! (`int_store_alpha`, 83f267dd).
//!
//! The fix (src/v3d/texture.rs `int_store_swizzle`): the TEXTURE_SHADER_STATE
//! of a four-channel integer class whose bind has `no_alpha` (GL_RED_INTEGER,
//! GL_RG_INTEGER, GL_RGB_INTEGER) has Swizzle A = One, as Mesa's R8I ..
//! RG32UI rows (SWIZ_X001, SWIZ_XY01). The RGBA integer formats keep alpha.
//!
//! What this checks: the GL core and the real V3D back end, the dEQP flow
//! per format and target (texture of NULL, the layer or face attached, an
//! integer draw into it, then a draw on the window that samples it), and
//! the record the back end packs with the real `driver/src/v3d/v3d_tex.c`:
//! its Texture type (the wide class) and its four swizzle fields (bits
//! 108-119, v3d_packet.xml "Texture Shader State", max_ver 42). The job
//! builder is a stand-in, so no picture is drawn: words, not pixels.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_fbo_color_pi4_v3d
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
/// One draw handed to the job builder: its fragment-stage sampler bindings.
#[derive(Clone)]
struct Draw {
    tmu: Vec<V3dJobTmu>,
}
static DRAWS: Mutex<Vec<Draw>> = Mutex::new(Vec::new());

fn log_lines() -> Vec<String> {
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn draws() -> Vec<Draw> {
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
    let draw = Draw { tmu: records(d.tmu, d.num_tmu) };
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).push(draw);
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_fbo_color_pi4_v3d");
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
use yakogl::gl::framebuffer::*;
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

/// Make `vs` + `fs` the current program, its sampler `s` on unit 0.
fn program(vs: &str, fs: &str) -> GLuint {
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
        glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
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

/* ---- the twelve formats and the four targets of fbo.color ---- */

/// One integer colour format: the GL names dEQP uploads it with, its
/// channels, and the four-channel class the V3D samples it as.
#[derive(Clone, Copy, Debug)]
struct Format {
    name: &'static str,
    ifmt: GLenum,
    format: GLenum,
    ty: GLenum,
    signed: bool,
    /// The TEXTURE_SHADER_STATE's Texture type (v3d_packet.xml).
    wide: u32,
}

const fn f(name: &'static str, ifmt: GLenum, format: GLenum, ty: GLenum, signed: bool, wide: u32) -> Format {
    Format { name, ifmt, format, ty, signed, wide }
}

const R8I_: u32 = V3D_TEXTURE_DATA_FORMAT_RGBA8I;
const R8UI_: u32 = V3D_TEXTURE_DATA_FORMAT_RGBA8UI;
const R16I_: u32 = V3D_TEXTURE_DATA_FORMAT_RGBA16I;
const R16UI_: u32 = V3D_TEXTURE_DATA_FORMAT_RGBA16UI;
const R32I_: u32 = V3D_TEXTURE_DATA_FORMAT_RGBA32I;
const R32UI_: u32 = V3D_TEXTURE_DATA_FORMAT_RGBA32UI;

/// The twelve formats of the 48 Fail rows.
const NARROW: [Format; 12] = [
    f("r8i", GL_R8I, GL_RED_INTEGER, GL_BYTE, true, R8I_),
    f("r8ui", GL_R8UI, GL_RED_INTEGER, GL_UNSIGNED_BYTE, false, R8UI_),
    f("rg8i", GL_RG8I, GL_RG_INTEGER, GL_BYTE, true, R8I_),
    f("rg8ui", GL_RG8UI, GL_RG_INTEGER, GL_UNSIGNED_BYTE, false, R8UI_),
    f("r16i", GL_R16I, GL_RED_INTEGER, GL_SHORT, true, R16I_),
    f("r16ui", GL_R16UI, GL_RED_INTEGER, GL_UNSIGNED_SHORT, false, R16UI_),
    f("rg16i", GL_RG16I, GL_RG_INTEGER, GL_SHORT, true, R16I_),
    f("rg16ui", GL_RG16UI, GL_RG_INTEGER, GL_UNSIGNED_SHORT, false, R16UI_),
    f("r32i", GL_R32I, GL_RED_INTEGER, GL_INT, true, R32I_),
    f("r32ui", GL_R32UI, GL_RED_INTEGER, GL_UNSIGNED_INT, false, R32UI_),
    f("rg32i", GL_RG32I, GL_RG_INTEGER, GL_INT, true, R32I_),
    f("rg32ui", GL_RG32UI, GL_RG_INTEGER, GL_UNSIGNED_INT, false, R32UI_),
];

/// The four-channel integer formats, which pass on the Pi 4 in every group:
/// their alpha is the texel's.
const RGBA: [Format; 6] = [
    f("rgba8i", GL_RGBA8I, GL_RGBA_INTEGER, GL_BYTE, true, R8I_),
    f("rgba8ui", GL_RGBA8UI, GL_RGBA_INTEGER, GL_UNSIGNED_BYTE, false, R8UI_),
    f("rgba16i", GL_RGBA16I, GL_RGBA_INTEGER, GL_SHORT, true, R16I_),
    f("rgba16ui", GL_RGBA16UI, GL_RGBA_INTEGER, GL_UNSIGNED_SHORT, false, R16UI_),
    f("rgba32i", GL_RGBA32I, GL_RGBA_INTEGER, GL_INT, true, R32I_),
    f("rgba32ui", GL_RGBA32UI, GL_RGBA_INTEGER, GL_UNSIGNED_INT, false, R32UI_),
];

/// The group of `fbo.color` and its texture target.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Tex2d,
    TexCube,
    Tex2dArray,
    Tex3d,
}

/// Texels a side, and layers of the array and slices of the 3D texture.
const SIDE: GLsizei = 8;
const LAYERS: GLsizei = 4;

impl Kind {
    fn target(self) -> GLenum {
        match self {
            Kind::Tex2d => GL_TEXTURE_2D,
            Kind::TexCube => GL_TEXTURE_CUBE_MAP,
            Kind::Tex2dArray => GL_TEXTURE_2D_ARRAY,
            Kind::Tex3d => GL_TEXTURE_3D,
        }
    }
    /// The sampler type (without its i / u prefix) and the look-up.
    fn sampler(self) -> (&'static str, &'static str) {
        match self {
            Kind::Tex2d => ("sampler2D", "texture(s, v.xy * 0.5 + 0.5)"),
            Kind::TexCube => ("samplerCube", "texture(s, vec3(1.0, v.y, -v.x))"),
            Kind::Tex2dArray => ("sampler2DArray", "texture(s, vec3(v.xy * 0.5 + 0.5, 1.0))"),
            Kind::Tex3d => ("sampler3D", "texture(s, vec3(v.xy * 0.5 + 0.5, 0.375))"),
        }
    }
}

/// A `kind` texture of `fmt` with no texels (glTexImage*(..., NULL), as
/// the dEQP case makes it), NEAREST (an integer texture is not filterable),
/// bound to unit 0.
fn texture(kind: Kind, fmt: Format) -> GLuint {
    let target = kind.target();
    let (i, n) = (fmt.ifmt as GLint, core::ptr::null());
    let mut t = 0;
    // SAFETY: plain GL calls; no texels are read.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(target, t);
        match kind {
            Kind::Tex2d => glTexImage2D(target, 0, i, SIDE, SIDE, 0, fmt.format, fmt.ty, n),
            Kind::TexCube => {
                for face in 0..6 {
                    let t = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                    glTexImage2D(t, 0, i, SIDE, SIDE, 0, fmt.format, fmt.ty, n);
                }
            }
            _ => glTexImage3D(target, 0, i, SIDE, SIDE, LAYERS, 0, fmt.format, fmt.ty, n),
        }
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(target, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(target, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "{} {kind:?}: the texture: {:?}", fmt.name, log_lines());
    t
}

/// The record at `gpu` in the fake GPU memory: its first 16 bytes, as the
/// little-endian 128-bit value v3d_packet.xml numbers the bits of.
fn record(gpu: u32) -> u128 {
    with_platform(|p| {
        let gpu = u64::from(gpu);
        let (base, a) = p.allocs.range(..=gpu).next_back().expect("an allocation below the record");
        let off = (gpu - base) as usize;
        assert!(off + V3D_TEX_STATE_BYTES <= a.size, "the record lies in its allocation");
        let mut b = [0u8; 16];
        // SAFETY: inside the allocation (checked above).
        unsafe { core::ptr::copy_nonoverlapping((a.mem.as_ptr() as *const u8).add(off), b.as_mut_ptr(), 16) };
        u128::from_le_bytes(b)
    })
}

/// What the window draw's unit 0 record says: (Texture type, [Swizzle R,
/// G, B, A]) (v3d_packet.xml "Texture Shader State", max_ver 42: type at
/// bit 100, size 7; the swizzles at 108, 111, 114, 117, size 3).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Sampled {
    type_: u32,
    swizzle: [u8; 4],
}

/// dEQP's flow for one `fbo.color.<kind>.<fmt>` case, as far as the
/// sampling record: the texture made without texels, layer / face 0 (cube:
/// +X) attached to a framebuffer that is complete, an integer draw into it
/// under the format's write mask, then a draw on the window that samples
/// the texture with an `isampler*` / `usampler*`. The window draw's record.
fn case(kind: Kind, fmt: Format) -> Sampled {
    let what = format!("{} {kind:?}", fmt.name);
    let t = texture(kind, fmt);
    let (p, it) = if fmt.signed { ("i", "ivec4") } else { ("u", "uvec4") };
    let mut fb = 0;
    // SAFETY: plain GL calls on names this case made.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        match kind {
            Kind::Tex2d => glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, t, 0),
            Kind::TexCube => {
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_CUBE_MAP_POSITIVE_X, t, 0)
            }
            _ => glFramebufferTextureLayer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, t, 0, 1),
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{what}: complete");
        glViewport(0, 0, SIDE, SIDE);
    }
    /* dEQP's texture-to-FBO shader writes the absent channels as 0 (its
     * output scale is valueMax - valueMin, 0 for an absent channel) */
    let into = format!(
        "#version 300 es\nprecision highp float;\nlayout(location = 0) out highp {it} o;\n\
         void main() {{ o = {it}(5, 6, 0, 0); }}\n"
    );
    let p_into = program(VS, &into);
    assert_eq!(draw_triangle(), GL_NO_ERROR, "{what}: the draw into the texture: {:?}", log_lines());
    let (ty, call) = kind.sampler();
    let window = format!(
        "#version 300 es\nprecision highp float;\nprecision highp {p}{ty};\nuniform {p}{ty} s;\n\
         in highp vec4 v;\nout vec4 o;\nvoid main() {{ o = vec4({call}) * 0.004; }}\n"
    );
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, 32, 32);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(kind.target(), t);
    }
    let p_window = program(VS, &window);
    assert_eq!(draw_triangle(), GL_NO_ERROR, "{what}: the window draw: {:?}", log_lines());
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let lines = log_lines();
    assert!(!lines.iter().any(|l| l.contains("refused")), "{what}: {lines:?}");
    let d = draws();
    assert_eq!(d.len(), 2, "{what}: the draw into the texture and the window draw: {lines:?}");
    let u = d[1].tmu.iter().find(|u| u.unit == 0).unwrap_or_else(|| panic!("{what}: unit 0 bound: {:?}", d[1].tmu));
    assert_ne!(u.tex_state, 0, "{what}: the unit has its texture record");
    let r = record(u.tex_state);
    let field = |start: u32, size: u32| ((r >> start) & ((1u128 << size) - 1)) as u32;
    // SAFETY: plain GL calls on names this case made.
    unsafe {
        glDeleteProgram(p_into);
        glDeleteProgram(p_window);
        glDeleteFramebuffers(1, &fb);
        glDeleteTextures(1, &t);
    }
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    Sampled {
        type_: field(100, 7),
        swizzle: [field(108, 3) as u8, field(111, 3) as u8, field(114, 3) as u8, field(117, 3) as u8],
    }
}

const R: u8 = V3D_SWIZZLE_RED;
const G: u8 = V3D_SWIZZLE_GREEN;
const B: u8 = V3D_SWIZZLE_BLUE;
const A: u8 = V3D_SWIZZLE_ALPHA;
const ONE: u8 = V3D_SWIZZLE_ONE;

/// Every R and RG integer format of the group samples its wide class with
/// Swizzle A = One: alpha reads 1 whatever the store's alpha lane holds.
/// Red, green and blue read the store's lanes (green and blue of an R or RG
/// format are 0 there: the upload's zeros, kept by the draw's write mask).
fn narrow_formats_read_alpha_one(kind: Kind) {
    let _g = rig();
    for fmt in NARROW {
        let s = case(kind, fmt);
        assert_eq!(
            s,
            Sampled { type_: fmt.wide, swizzle: [R, G, B, ONE] },
            "fbo.color.{}.{}: the wide class, alpha One",
            format!("{kind:?}").to_lowercase(),
            fmt.name
        );
    }
}

/// `fbo.color.tex2d.{r,rg}{8,16,32}{i,ui}` (12 Fail rows at 87881c78).
#[test]
fn tex2d_r_and_rg_integer_textures_sample_alpha_one() {
    narrow_formats_read_alpha_one(Kind::Tex2d);
}

/// `fbo.color.texcube.{r,rg}{8,16,32}{i,ui}` (12 Fail rows at 87881c78).
#[test]
fn texcube_r_and_rg_integer_textures_sample_alpha_one() {
    narrow_formats_read_alpha_one(Kind::TexCube);
}

/// `fbo.color.tex2darray.{r,rg}{8,16,32}{i,ui}` (12 Fail rows at 87881c78).
#[test]
fn tex2darray_r_and_rg_integer_textures_sample_alpha_one() {
    narrow_formats_read_alpha_one(Kind::Tex2dArray);
}

/// `fbo.color.tex3d.{r,rg}{8,16,32}{i,ui}` (12 Fail rows at 87881c78).
#[test]
fn tex3d_r_and_rg_integer_textures_sample_alpha_one() {
    narrow_formats_read_alpha_one(Kind::Tex3d);
}

/// Control: the RGBA integer formats (Pass on the Pi 4 in every group) keep
/// the texel's alpha (Swizzle A = Alpha) in all four targets.
#[test]
fn rgba_integer_textures_keep_the_texels_alpha() {
    let _g = rig();
    for kind in [Kind::Tex2d, Kind::TexCube, Kind::Tex2dArray, Kind::Tex3d] {
        for fmt in RGBA {
            assert_eq!(case(kind, fmt), Sampled { type_: fmt.wide, swizzle: [R, G, B, A] }, "{} {kind:?}", fmt.name);
        }
    }
}
