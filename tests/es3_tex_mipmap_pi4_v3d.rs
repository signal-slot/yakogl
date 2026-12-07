// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3.functional.texture.mipmap.{2d,cube,3d}.{min_lod,max_lod,
//! base_level} on the V3D 4.2 (Pi 4), on the host (plan #428 item
//! fix-tex-mipmap). The board failed 28 of these at 87881c78 (image T07,
//! tools/cts/log/2026-11-pi4-gles3-87881c78-tex2, "Image verification
//! failed"): 2d/3d min_lod and max_lod, cube min_lod, 2d and cube
//! base_level, 4 min filters each.
//!
//! Each case is one frame of a 4x4 grid of cells: before each cell's draw
//! it sets one parameter of the same texture (es3fTextureMipmapTests.cpp,
//! `Texture2DLodControlCase` and its cube and 3D twins: GL_TEXTURE_MIN_LOD
//! from `getMinLodForCell`, GL_TEXTURE_MAX_LOD from `getMaxLodForCell`,
//! GL_TEXTURE_BASE_LEVEL from a hash), then reads the frame back once. The
//! textures are dEQP's: 2D 64x64 and cube 64 (seven levels), 3D 32x32x32
//! (six), every level given, REPEAT, mag NEAREST.
//!
//! Each cell's draw is read here from what the job builder got: the
//! sampler state's Min and Max Level of Detail (u4.8 fields at bits 8-19
//! and 20-31 of the record's first word, v3d_packet.xml SAMPLER_STATE) and
//! the texture shader state's Base Level and Max Level (byte 15, bits 7:4
//! and 3:0). Host pictures are not real (LINUX OSAL), so the records are
//! the evidence; they are compared with what Mesa's V3D driver writes
//! (v3dx_state.c of Mesa 26.2.1, `v3d_upload_sampler_state_variant`: the
//! state tracker's min_lod / max_lod, clamped to [0, 15] with max not below
//! min, and 1/256 under a mip filter NONE; `v3d_setup_texture_shader_state`:
//! Base Level = the view's first level, Max Level its last).
//!
//! * min_lod / max_lod (20 rows): `texture::sampler` (src/v3d/texture.rs)
//!   built every sampler record from GL's default range (-1000, 1000), so
//!   every cell sampled with the fields (0, 15) whatever GL_TEXTURE_MIN_LOD
//!   / MAX_LOD said. The fix takes the binding's range
//!   (`GlesTextureBind::lod_range`), and the sampler cache, keyed by the
//!   whole `V3dSampler`, packs one record per range.
//! * base_level (8 rows): at 87881c78 the TMU record's Base Level was 0
//!   for every base level; 528dede82 (2026-11-27, #1261) applied it. The
//!   base_level tests here guard that each cell's draw gets its own record
//!   at its base level within one frame.
//!
//! HOST-ONLY: no board run here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_tex_mipmap_pi4_v3d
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_tex_mipmap_pi4_v3d");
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

/// `len` bytes at GPU address `gpu` of the fake memory.
fn read_gpu(gpu: u32, len: usize) -> Vec<u8> {
    with_platform(|p| {
        let gpu = u64::from(gpu);
        let (base_addr, a) = p.allocs.range(..=gpu).next_back().expect("an allocation below the record");
        let off = (gpu - base_addr) as usize;
        assert!(off + len <= a.size, "the record lies in its allocation");
        // SAFETY: inside the allocation (checked above).
        unsafe { std::slice::from_raw_parts((a.mem.as_ptr() as *const u8).add(off), len) }.to_vec()
    })
}

/* ---- dEQP's textures and cell values ---- */

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Tex2d,
    Cube,
    Tex3d,
}

const KINDS: [Kind; 3] = [Kind::Tex2d, Kind::Cube, Kind::Tex3d];

impl Kind {
    fn target(self) -> GLenum {
        match self {
            Kind::Tex2d => GL_TEXTURE_2D,
            Kind::Cube => GL_TEXTURE_CUBE_MAP,
            Kind::Tex3d => GL_TEXTURE_3D,
        }
    }
    /// Level 0's edge: 64 (2D, cube), 32 (3D, also 32 deep).
    fn size(self) -> usize {
        match self {
            Kind::Tex3d => 32,
            _ => 64,
        }
    }
    /// The whole chain: log2(size) + 1.
    fn levels(self) -> u32 {
        self.size().trailing_zeros() + 1
    }
    /// The fragment shader: one `texture()` of unit 0.
    fn fs(self) -> String {
        let (ty, coord) = match self {
            Kind::Tex2d => ("sampler2D", "v.xy * 4.0"),
            Kind::Cube => ("samplerCube", "vec3(1.0, v.xy)"),
            Kind::Tex3d => ("sampler3D", "vec3(v.xy * 4.0, v.x)"),
        };
        format!(
            "#version 300 es\nprecision highp float;\nprecision highp {ty};\nuniform {ty} s;\nin highp vec4 v;\n\
             out vec4 o;\nvoid main() {{ o = texture(s, {coord}); }}\n"
        )
    }
}

/// `getMinLodForCell` of es3fTextureMipmapTests.cpp.
const MIN_LOD: [f32; 16] = [1.0, 3.5, 2.0, -2.0, 0.0, 3.0, 10.0, 4.8, 5.8, 5.7, -1.9, 4.0, 6.5, 7.1, -1e10, 1000.0];
/// `getMaxLodForCell` of es3fTextureMipmapTests.cpp (16 of its 17 values
/// reach the 16 cells).
const MAX_LOD: [f32; 16] = [0.0, 0.2, 0.7, 0.4, 1.3, 0.0, 0.5, 1.2, -2.0, 1.0, 0.1, 0.3, 2.7, 1.2, 10.0, -1000.0];

/// dEQP's four min filters of the lod-control groups (`_linear_linear`,
/// `_linear_nearest`, `_nearest_linear`, `_nearest_nearest`: the second
/// word is the mip filter).
const MIN_FILTERS: [GLenum; 4] =
    [GL_LINEAR_MIPMAP_LINEAR, GL_LINEAR_MIPMAP_NEAREST, GL_NEAREST_MIPMAP_LINEAR, GL_NEAREST_MIPMAP_NEAREST];

/// dEQP's texture of the `kind` lod-control case on unit 0: every level of
/// the chain given (each a solid colour there; zeroes here, the texels do
/// not matter to the records), REPEAT, mag NEAREST, min `min_filter`.
fn texture(kind: Kind, min_filter: GLenum) -> GLuint {
    let target = kind.target();
    let mut t = 0;
    // SAFETY: plain GL calls; the texels outlive each upload.
    unsafe {
        glGenTextures(1, &mut t);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(target, t);
        for level in 0..kind.levels() {
            let w = (kind.size() >> level).max(1);
            let l = level as GLint;
            let n = w as GLsizei;
            match kind {
                Kind::Tex2d => {
                    let texels = vec![0u8; w * w * 4];
                    let p = texels.as_ptr() as *const c_void;
                    glTexImage2D(target, l, GL_RGBA8 as GLint, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
                }
                Kind::Cube => {
                    let texels = vec![0u8; w * w * 4];
                    let p = texels.as_ptr() as *const c_void;
                    for face in 0..6 {
                        let f = GL_TEXTURE_CUBE_MAP_POSITIVE_X + face;
                        glTexImage2D(f, l, GL_RGBA8 as GLint, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
                    }
                }
                Kind::Tex3d => {
                    let texels = vec![0u8; w * w * w * 4];
                    let p = texels.as_ptr() as *const c_void;
                    glTexImage3D(target, l, GL_RGBA8 as GLint, n, n, n, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
                }
            }
        }
        glTexParameteri(target, GL_TEXTURE_WRAP_S, GL_REPEAT as GLint);
        glTexParameteri(target, GL_TEXTURE_WRAP_T, GL_REPEAT as GLint);
        glTexParameteri(target, GL_TEXTURE_WRAP_R, GL_REPEAT as GLint);
        glTexParameteri(target, GL_TEXTURE_MIN_FILTER, min_filter as GLint);
        glTexParameteri(target, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    }
    assert_eq!(err(), GL_NO_ERROR, "the upload of {kind:?}: {:?}", log_lines());
    t
}

/// What one cell's draw hands the TMU for unit 0.
#[derive(Debug, PartialEq, Clone, Copy)]
struct Cell {
    /// The texture shader state's (Base Level, Max Level).
    levels: (u32, u32),
    /// The sampler state's (Min LOD, Max LOD) fields, in 1/256 of a level.
    lod: (u32, u32),
}

/// One dEQP lod-control case: a `kind` texture with `min_filter`, then 16
/// cells in one frame, `set(target, cell)` before each cell's draw, and the
/// frame finished once. Each cell's [`Cell`], in draw order.
fn run_case(kind: Kind, min_filter: GLenum, set: impl Fn(GLenum, usize)) -> Vec<Cell> {
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    LOG.lock().unwrap_or_else(|e| e.into_inner()).clear();
    DRAWS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let t = texture(kind, min_filter);
    let p = program(VS, &kind.fs());
    for cell in 0..16 {
        set(kind.target(), cell);
        assert_eq!(err(), GL_NO_ERROR, "{kind:?} cell {cell}: the parameter is accepted");
        assert_eq!(draw_triangle(), GL_NO_ERROR, "{kind:?} cell {cell}: the draw is accepted: {:?}", log_lines());
    }
    // SAFETY: plain GL call.
    unsafe { glFinish() };
    let lines = log_lines();
    assert!(!lines.iter().any(|l| l.contains("refused")), "{kind:?}: {lines:?}");
    let draws = draws();
    assert_eq!(draws.len(), 16, "{kind:?}: the 16 cells reached the job builder: {lines:?}");
    let cells = draws
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let u = d.tmu.iter().find(|u| u.unit == 0).unwrap_or_else(|| panic!("{kind:?} cell {i}: unit 0"));
            assert_ne!(u.tex_state, 0, "{kind:?} cell {i}: the unit has its texture record");
            assert_ne!(u.sampler, 0, "{kind:?} cell {i}: the unit has its sampler record");
            let b15 = read_gpu(u.tex_state, V3D_TEX_STATE_BYTES)[15];
            let s = read_gpu(u.sampler, V3D_SAMPLER_STATE_BYTES);
            let w0 = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
            Cell { levels: (u32::from(b15 >> 4), u32::from(b15 & 15)), lod: ((w0 >> 8) & 0xfff, (w0 >> 20) & 0xfff) }
        })
        .collect();
    // SAFETY: plain GL calls.
    unsafe {
        glDeleteProgram(p);
        glDeleteTextures(1, &t);
    }
    cells
}

/// Mesa's u4.8 LOD field for a GL value: GL's value in the GL core's
/// 1/256 steps (rounded down, +-127 levels), clamped to [0, 15].
fn lod_field(v: f32) -> u32 {
    let steps = (v.clamp(-127.0, 127.0) * 256.0).floor();
    steps.clamp(0.0, 15.0 * 256.0) as u32
}

/// Mesa's (Min LOD, Max LOD) fields for the GL range (min, max): both
/// clamped to [0, 15], max not below min (`v3d_upload_sampler_state_variant`).
fn lod_fields(min: f32, max: f32) -> (u32, u32) {
    let (lo, hi) = (lod_field(min), lod_field(max));
    (lo, hi.max(lo))
}

/* ---- min_lod: 2d, cube, 3d (12 of the 28 rows) ---- */

/// dEQP's `mipmap.{2d,cube,3d}.min_lod.*`: each cell's GL_TEXTURE_MIN_LOD
/// reaches its own sampler record (Min LOD = the value clamped to [0, 15],
/// Max LOD 15 from the default MAX_LOD 1000), and the texture record stays
/// at levels (0, last). Before the fix every cell's fields were (0, 15).
#[test]
fn min_lod_cells_each_carry_their_min_lod_in_the_sampler() {
    let _g = rig();
    for kind in KINDS {
        for f in MIN_FILTERS {
            let cells = run_case(kind, f, |target, cell| {
                // SAFETY: plain GL call.
                unsafe { glTexParameterf(target, GL_TEXTURE_MIN_LOD, MIN_LOD[cell]) };
            });
            for (i, c) in cells.iter().enumerate() {
                let want = Cell { levels: (0, kind.levels() - 1), lod: lod_fields(MIN_LOD[i], 1000.0) };
                assert_eq!(*c, want, "{kind:?} filter {f:#x} cell {i} (MIN_LOD {})", MIN_LOD[i]);
            }
        }
    }
}

/* ---- max_lod: 2d, 3d (8 rows; cube passed at 87881c78) ---- */

/// dEQP's `mipmap.{2d,cube,3d}.max_lod.*`: each cell's GL_TEXTURE_MAX_LOD
/// reaches its own sampler record (Min LOD 0 from the default MIN_LOD
/// -1000, Max LOD = the value clamped to [0, 15]). Before the fix every
/// cell's fields were (0, 15).
#[test]
fn max_lod_cells_each_carry_their_max_lod_in_the_sampler() {
    let _g = rig();
    for kind in KINDS {
        for f in MIN_FILTERS {
            let cells = run_case(kind, f, |target, cell| {
                // SAFETY: plain GL call.
                unsafe { glTexParameterf(target, GL_TEXTURE_MAX_LOD, MAX_LOD[cell]) };
            });
            for (i, c) in cells.iter().enumerate() {
                let want = Cell { levels: (0, kind.levels() - 1), lod: lod_fields(-1000.0, MAX_LOD[i]) };
                assert_eq!(*c, want, "{kind:?} filter {f:#x} cell {i} (MAX_LOD {})", MAX_LOD[i]);
            }
        }
    }
}

/// The cells are not all the last cell's: within the one frame the 16
/// MIN_LOD cells carry 13 distinct (Min LOD, Max LOD) pairs (-2, 0, -1.9
/// and -1e10 all clamp to 0; 1000 to 15), so a sampler cache keyed on
/// anything less than the range would show.
#[test]
fn min_lod_cells_differ_within_one_frame() {
    let _g = rig();
    let cells = run_case(Kind::Tex2d, GL_LINEAR_MIPMAP_LINEAR, |target, cell| {
        // SAFETY: plain GL call.
        unsafe { glTexParameterf(target, GL_TEXTURE_MIN_LOD, MIN_LOD[cell]) };
    });
    let mut distinct: Vec<(u32, u32)> = cells.iter().map(|c| c.lod).collect();
    distinct.sort_unstable();
    distinct.dedup();
    let mut want: Vec<(u32, u32)> = MIN_LOD.iter().map(|&m| lod_fields(m, 1000.0)).collect();
    want.sort_unstable();
    want.dedup();
    assert_eq!(distinct, want);
    assert_eq!(distinct.len(), 13, "{distinct:?}");
}

/* ---- base_level: 2d, cube (8 rows; 3d passed at 87881c78) ---- */

/// dEQP's `mipmap.{2d,cube,3d}.base_level.*`: each cell's
/// GL_TEXTURE_BASE_LEVEL reaches its own texture record (Base Level = the
/// base level, Max Level the last level), with the sampler's full range
/// (0, 15). Fixed by 528dede82 after 87881c78; a guard here.
#[test]
fn base_level_cells_each_carry_their_base_level_in_the_texture_record() {
    let _g = rig();
    for kind in KINDS {
        let levels = kind.levels();
        let base = |cell: usize| ((cell as u32) * 5 + 3) % levels;
        for f in MIN_FILTERS {
            let cells = run_case(kind, f, |target, cell| {
                // SAFETY: plain GL call.
                unsafe { glTexParameteri(target, GL_TEXTURE_BASE_LEVEL, base(cell) as GLint) };
            });
            for (i, c) in cells.iter().enumerate() {
                let want = Cell { levels: (base(i), levels - 1), lod: (0, 15 * 256) };
                assert_eq!(*c, want, "{kind:?} filter {f:#x} cell {i} (BASE_LEVEL {})", base(i));
            }
        }
    }
}

/// A mip filter NONE clamps both fields to 1/256 whatever the GL range
/// (Mesa's `v3d_upload_sampler_state_variant`): MIN_LOD 2.0 / MAX_LOD 3.0
/// under GL_LINEAR still reads level 0 (the base level).
#[test]
fn no_mip_filter_clamps_the_range_to_the_base_level() {
    let _g = rig();
    let cells = run_case(Kind::Tex2d, GL_LINEAR, |target, _| {
        // SAFETY: plain GL calls.
        unsafe {
            glTexParameterf(target, GL_TEXTURE_MIN_LOD, 2.0);
            glTexParameterf(target, GL_TEXTURE_MAX_LOD, 3.0);
        }
    });
    for (i, c) in cells.iter().enumerate() {
        assert_eq!(c.lod, (1, 1), "cell {i}");
    }
}
