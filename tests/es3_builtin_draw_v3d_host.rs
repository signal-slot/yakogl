// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The draw of dEQP's shader executor on the V3D, through the real GL core
//! and the real V3D back end: a guard for the 1,034 host dEQP-GLES3
//! `shaders.builtin_functions.precision` rows "Error in draw: glGetError()
//! returned GL_INVALID_OPERATION at glsShaderExecUtil.cpp:684" of the
//! HOST-ONLY V3D run at 26d1c4a2 (docs/es3/host-gles3-notpass.tsv, RC10).
//! HOST-ONLY.
//!
//! The cause was not the Linux OSAL. `FragmentOutExecutor::execute`
//! (VK-GL-CTS 93bca01, modules/glshared/glsShaderExecUtil.cpp lines 601-684)
//! sizes its framebuffer `min(GL_MAX_RENDERBUFFER_SIZE, numValues)` wide and
//! as many rows as the values need, one R32UI, RG32UI or RGBA32UI
//! renderbuffer per output location (ES contexts take `useIntOutputs`), and
//! draws one 1-pixel point per value. The GL core answers 4096 for
//! GL_MAX_RENDERBUFFER_SIZE (src/gl/state.rs), so the precision cases draw
//! 4096 x 2..6 targets. Until 6d2e7d0d6 (2026-11-17, #1261) the V3D's tile
//! memory stopped at `MAX_TARGET` 2048 a side (src/v3d/backend.rs), and
//! `draw_call` refused every such draw with -ENOTSUP, which the GL core
//! raises as GL_INVALID_OPERATION (src/gl/draw.rs `submit_draw`). The board
//! built from the same commits refused the same draws (its abort of images
//! S03-S08, docs/notes/v3d-large-targets.md); the host run counted them case
//! by case. Since 6d2e7d0d6 `MAX_TARGET` is 4096 and the draw is taken.
//!
//! Pinned here, the job builder and the GPU stood in for as in
//! tests/es3_v3d_refusal_gl.rs:
//!
//! - the executor's width is 4096 (GL_MAX_RENDERBUFFER_SIZE), the limit the
//!   V3D back end's `MAX_TARGET` must cover;
//! - one, two and three integer outputs (the shapes the precision group's
//!   executor makes: scalar, vec2 and vec3/vec4 results, and the two- and
//!   three-output functions such as `modf` and `frexp`) at the value counts
//!   that give 4096 x 1, 2, 5 and 6 targets: GL_NO_ERROR after the draw and
//!   after glFinish, and no `draw refused` line from the back end;
//! - the same draw in a vertex-stage program (the vertex cases pass their
//!   results to the fragment shader as flat varyings, the same framebuffer).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_builtin_draw_v3d_host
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
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::v3d::backend::{yakogl_backend_v3d, MAX_TARGET};
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_builtin_draw_v3d_host");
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
    g
}

/* ---- the executor's draw ---- */

use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};

/// The error flag, drained: the first error since the last call.
fn err() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
}

fn get_int(pname: GLenum) -> GLint {
    let mut v: GLint = 0;
    // SAFETY: one GLint out-parameter.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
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
        assert_eq!(ok, 1, "{text} did not compile: {:?}", log_lines());
        s
    }
}

/// Where the executor computes: in the fragment shader (the inputs pass as
/// flat varyings) or in the vertex shader (the results pass as flat
/// varyings and the fragment shader copies them out).
#[derive(Clone, Copy, Debug)]
enum Stage {
    Vertex,
    Fragment,
}

/// The output types of the outputs, in location order: `uint`, `uvec2`,
/// `uvec4` (an RGB result takes RGBA32UI: no RGB variant,
/// `getRenderbufferFormatForOutput`).
const OUT_TYPES: [(&str, &str, GLenum); 3] = [
    ("uint", "floatBitsToUint(abs(x))", GL_R32UI),
    ("uvec2", "floatBitsToUint(vec2(abs(x), sign(x)))", GL_RG32UI),
    ("uvec4", "floatBitsToUint(vec4(abs(x), floor(x), fract(x), 1.0))", GL_RGBA32UI),
];

/// The executor's program for `outs` outputs: attribute 0 `a_position`,
/// attribute 1 `a_in0`; outputs at locations 0..outs. The shape of
/// `generateVertexShader`/`generateFragmentShader` with `useIntOutputs`.
fn executor_program(stage: Stage, outs: usize) -> GLuint {
    let types = &OUT_TYPES[..outs];
    let (vs, fs) = match stage {
        Stage::Fragment => {
            let vs = String::from(
                "#version 300 es\nin highp vec4 a_position;\nin highp float a_in0;\n\
                 flat out highp float vtx_in0;\n\
                 void main() { gl_Position = a_position; gl_PointSize = 1.0; vtx_in0 = a_in0; }\n",
            );
            let mut fs = String::from("#version 300 es\nflat in highp float vtx_in0;\n");
            for (i, (t, _, _)) in types.iter().enumerate() {
                fs += &format!("layout(location = {i}) out highp {t} o_out{i};\n");
            }
            fs += "void main() {\n highp float x = vtx_in0;\n";
            for (i, (_, e, _)) in types.iter().enumerate() {
                fs += &format!(" o_out{i} = {e};\n");
            }
            fs += "}\n";
            (vs, fs)
        }
        Stage::Vertex => {
            let mut vs = String::from("#version 300 es\nin highp vec4 a_position;\nin highp float a_in0;\n");
            for (i, (t, _, _)) in types.iter().enumerate() {
                vs += &format!("flat out highp {t} vtx_out{i};\n");
            }
            vs += "void main() {\n gl_Position = a_position; gl_PointSize = 1.0;\n highp float x = a_in0;\n";
            for (i, (_, e, _)) in types.iter().enumerate() {
                vs += &format!(" vtx_out{i} = {e};\n");
            }
            vs += "}\n";
            let mut fs = String::from("#version 300 es\n");
            for (i, (t, _, _)) in types.iter().enumerate() {
                fs += &format!("flat in highp {t} vtx_out{i};\nlayout(location = {i}) out highp {t} o_out{i};\n");
            }
            fs += "void main() {\n";
            for i in 0..outs {
                fs += &format!(" o_out{i} = vtx_out{i};\n");
            }
            fs += "}\n";
            (vs, fs)
        }
    };
    let (v, f) = (shader(GL_VERTEX_SHADER, &vs), shader(GL_FRAGMENT_SHADER, &fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glBindAttribLocation(p, 1, c"a_in0".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{stage:?} x{outs} links: {:?}", log_lines());
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// `FragmentOutExecutor::execute` for `num_values` values and `outs`
/// outputs: returns the framebuffer size and the error after the draw (the
/// executor's "Error in draw" check, line 684) and after glFinish.
fn execute(stage: Stage, outs: usize, num_values: i32) -> ((i32, i32), GLenum, GLenum) {
    let max_rb = get_int(GL_MAX_RENDERBUFFER_SIZE);
    let fb_w = max_rb.min(num_values);
    let fb_h = num_values / fb_w + i32::from(num_values % fb_w != 0);
    assert!(fb_h <= max_rb);
    let mut positions = Vec::with_capacity(num_values as usize * 2);
    let mut inputs = Vec::with_capacity(num_values as usize);
    for i in 0..num_values {
        let (ix, iy) = (i % fb_w, i / fb_w);
        positions.push(-1.0 + 2.0 * ((ix as f32 + 0.5) / fb_w as f32));
        positions.push(-1.0 + 2.0 * ((iy as f32 + 0.5) / fb_h as f32));
        inputs.push(i as f32 * 0.01 - 20.0);
    }
    let prog = executor_program(stage, outs);
    let mut fb = 0;
    let mut rbs = [0u32; 3];
    // SAFETY: plain GL calls; the client arrays outlive the draw (glFinish).
    unsafe {
        glUseProgram(prog);
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(outs as GLsizei, rbs.as_mut_ptr());
        for (i, (_, _, format)) in OUT_TYPES[..outs].iter().enumerate() {
            glBindRenderbuffer(GL_RENDERBUFFER, rbs[i]);
            glRenderbufferStorage(GL_RENDERBUFFER, *format, fb_w, fb_h);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + i as u32, GL_RENDERBUFFER, rbs[i]);
        }
        glBindRenderbuffer(GL_RENDERBUFFER, 0);
        assert_eq!(err(), GL_NO_ERROR, "Failed to set up framebuffer object: {:?}", log_lines());
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        let bufs: Vec<GLenum> = (0..outs as u32).map(|i| GL_COLOR_ATTACHMENT0 + i).collect();
        glDrawBuffers(outs as GLsizei, bufs.as_ptr());
        assert_eq!(err(), GL_NO_ERROR, "glDrawBuffers()");
        glViewport(0, 0, fb_w, fb_h);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, positions.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 1, GL_FLOAT, 0, 0, inputs.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_POINTS, 0, num_values);
        let draw = err();
        glFinish();
        let finish = err();
        glDisableVertexAttribArray(0);
        glDisableVertexAttribArray(1);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fb);
        glDeleteRenderbuffers(outs as GLsizei, rbs.as_ptr());
        glUseProgram(0);
        glDeleteProgram(prog);
        ((fb_w, fb_h), draw, finish)
    }
}

fn refusals() -> Vec<String> {
    log_lines().into_iter().filter(|l| l.contains("draw refused")).collect()
}

/// The executor's width is GL_MAX_RENDERBUFFER_SIZE, 4096, and the V3D back
/// end's tile memory covers it: the size the 26d1c4a2 build refused.
#[test]
fn the_executor_width_is_within_the_v3d_target_limit() {
    let _g = rig();
    let max_rb = get_int(GL_MAX_RENDERBUFFER_SIZE);
    assert_eq!(max_rb, 4096, "the GL core's GL_MAX_RENDERBUFFER_SIZE");
    assert!(
        max_rb as u32 <= MAX_TARGET,
        "a renderbuffer of GL_MAX_RENDERBUFFER_SIZE ({max_rb}) a side must fit the V3D's MAX_TARGET ({MAX_TARGET})"
    );
}

/// The executor's draw in the fragment stage, 1 to 3 outputs, at value
/// counts giving 4096 x 1, 2, 5 and 6 targets: GL_NO_ERROR, no refusal.
#[test]
fn the_fragment_stage_executor_draw_raises_no_error() {
    let _g = rig();
    for outs in 1..=3 {
        for num_values in [4096, 4096 + 7, 4 * 4096 + 100, 6 * 4096] {
            LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let ((w, h), draw, finish) = execute(Stage::Fragment, outs, num_values);
            let what = format!("fragment x{outs}, {num_values} values, {w}x{h}");
            assert_eq!(w, 4096, "{what}");
            assert_eq!(draw, GL_NO_ERROR, "Error in draw: {what}: {:?}", log_lines());
            assert_eq!(finish, GL_NO_ERROR, "glFinish: {what}: {:?}", log_lines());
            assert!(refusals().is_empty(), "{what}: {:?}", refusals());
        }
    }
}

/// The same in the vertex stage (the results reach the fragment shader as
/// flat varyings; the framebuffer is the same).
#[test]
fn the_vertex_stage_executor_draw_raises_no_error() {
    let _g = rig();
    for outs in 1..=3 {
        for num_values in [2 * 4096, 5 * 4096 + 1] {
            LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let ((w, h), draw, finish) = execute(Stage::Vertex, outs, num_values);
            let what = format!("vertex x{outs}, {num_values} values, {w}x{h}");
            assert_eq!(draw, GL_NO_ERROR, "Error in draw: {what}: {:?}", log_lines());
            assert_eq!(finish, GL_NO_ERROR, "glFinish: {what}: {:?}", log_lines());
            assert!(refusals().is_empty(), "{what}: {:?}", refusals());
        }
    }
}
