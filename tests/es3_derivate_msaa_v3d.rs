// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES3 `shaders.derivate.{dfdx,dfdy,fwidth}.texture.msaa4.*`
//! shape on the V3D with `msaa-fbo` (plan #592 item fix-derivate-msaa4, RC8
//! family RC8-derivate-msaa), through the GL API, the real GL core and the
//! real V3D back end (`yakogl_backend_v3d`, its `draw_call`), on the host.
//! The harness is tests/es3_msaa_v3d.rs's: the job builder is stood in for
//! (it records what the back end hands it and draws nothing), the tile rule
//! is the real driver/src/v3d/v3d_frame.c and the texture layout the real
//! driver/src/v3d/v3d_tex.c.
//!
//! The case, as es3fShaderDerivateTests.cpp (TextureDerivateCase, the
//! `msaa4` row of `s_textureConfigs`) makes it: a 99x133 RGBA8 renderbuffer
//! of 4 samples alone on colour attachment 0; a 99x133 texture (RGBA32F for
//! highp, RGBA16F for mediump, NEAREST, CLAMP_TO_EDGE) on unit 1 filled with
//! gradients; glClear of colour, depth and stencil with (0.125, 0.25, 0.5,
//! 1); GL_FRAGMENT_SHADER_DERIVATIVE_HINT GL_DONT_CARE; viewport 0,0,99,133;
//! two triangles of six u16 indices from client arrays; the fragment shader
//! `res = FUNC(texture(u_sampler, v_coord)SWIZZLE) * u_scale + u_bias`; then
//! a resolve blit (NEAREST) into a single-sample 99x133 RGBA8 renderbuffer
//! and glReadPixels RGBA/UNSIGNED_BYTE. The threshold is the surface's
//! (1/255 per channel, scaled back by u_scale) or the precision's, whichever
//! is larger; the one-pixel edge is not compared.
//!
//! What this file pins, for one dfdx (float highp), one dfdy (vec2 mediump)
//! and one fwidth (vec4 mediump) case:
//!
//! - the GL core hands the V3D one draw of `samples` 4, one target (the
//!   renderbuffer, its identity), the full sample mask and no alpha to
//!   coverage, the texture bound, and the real `draw_call` takes it;
//! - the job is the shape Mesa's v3d makes for one RGBA8 cbuf of 4 samples
//!   (v3d_job.c: `job->msaa` when the cbuf has more than one sample;
//!   `v3d_choose_tile_size`: one RT at 4x and 32 bpp is 32x32; the
//!   multisampled resource laid out at twice the width and height, UIF):
//!   `msaa` set (the RCL's `multisample_mode_4x`), the 99x133 frame, the
//!   tile 32x32, the RT's own sample buffer (laid out as
//!   `msaa_hw::v3d::ms_layout` gives it at 4 bytes a sample, page aligned)
//!   besides its raster target (the resolve store), started from the clear
//!   colour, not loaded. Mesa resolves in a TLB blit job of its own (load
//!   ALL_SAMPLES, store with decimate 4X); yakogl stores the resolved image
//!   in the same job (docs/notes/v3d-msaa-es3.md (3)), so the blit is a copy
//!   of the renderbuffer's image: both the blit and the read-back give no
//!   error;
//! - the fragment shader is the one a single-sample FBO of the same size and
//!   format gets: the same compiled shader (`GlesDraw::fs`) and code
//!   (`fs_usc_gpu`). Mesa's v3d sets `v3d_fs_key::msaa` for a 4x job, but
//!   for this shader nothing reads it: `nir_intrinsic_ddx/ddy` are FDX/FDY
//!   of the quad either way (nir_to_vir.c), and `msaa` only changes
//!   per-sample interpolation (`load_barycentric_at_*`,
//!   `load_interpolated_input`), output reads (fbfetch) and logic-op
//!   lowering, none of which the shader has. yakogl's only sample-dependent
//!   key, `LodKey::sample_kill`, is the PowerVR's (the V3D compiler is not
//!   sensitive to it, and with the full mask and no alpha to coverage it is
//!   off anyway). So the derivatives are the 1x ones, as on Mesa.
//!
//! What a host test cannot see: the control list (the stand-in emits no
//! words; tools/v3d/job_check.c part_msaa pins the C builder's 4x loads and
//! stores), the derivative values and the pixels (nothing is drawn).
//! HOST-ONLY, BOARD-UNVERIFIED: the reTerminal slice of these rows decides.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_derivate_msaa_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "gpu-v3d",
    feature = "msaa-fbo",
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
use yakogl::backend::{GlesDraw, GLES_MAX_TARGETS, GLES_SURF_RGBA8888};
use yakogl::gl::buffer::glBindBuffer;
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
use yakogl::v3d::backend::yakogl_backend_v3d;
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/// One draw as the V3D back end was handed it, and what it answered.
#[derive(Clone, Debug)]
struct GlSeen {
    /// An application draw (vertices), not a clear alone.
    draws: bool,
    /// `targets[..num_targets]`: (gpu, format).
    targets: Vec<(u64, u8)>,
    samples: u8,
    /// `target_id`, `target_gen` and the per-target arrays.
    id: (u32, u32),
    ids: [u32; GLES_MAX_TARGETS],
    gens: [u32; GLES_MAX_TARGETS],
    sample_mask: u8,
    alpha_to_coverage: bool,
    /// `num_textures`, `index_count`, `viewport`.
    textures: u8,
    index_count: u32,
    viewport: [i32; 4],
    /// The fragment shader (`fs`, as an address) and its code (`fs_usc_gpu`).
    fs: usize,
    fs_usc: u64,
    /// `draw_call`'s answer (0, or the refusal's -errno).
    rc: i32,
}

/* ---- the job builder, the tile rule and the platform (tests/es3_four_rt_v3d.rs) ---- */

#[derive(Default)]
struct Seen {
    jobs: Vec<V3dJobTarget>,
    clears: Vec<V3dJobClear>,
    /// The vertex count of each draw the job builder was handed.
    draws: Vec<u32>,
    tilings: Vec<Tiling>,
    /// What the V3D back end was handed by each draw, and its answer.
    gl: Vec<GlSeen>,
    log: Vec<String>,
}

/// One call of the tile rule: what was asked, the tile it answered.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tiling {
    rts: u32,
    msaa: bool,
    max_bpp: u32,
    tile: (u32, u32),
}

static SEEN: Mutex<Seen> = Mutex::new(Seen {
    jobs: Vec::new(),
    clears: Vec::new(),
    draws: Vec::new(),
    tilings: Vec::new(),
    gl: Vec::new(),
    log: Vec::new(),
});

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
    // SAFETY: the job's BCL is live; the draw's slices are as long as it says.
    unsafe {
        (*j.bcl).used += 120;
        seen(|s| s.draws.push(d.count));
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("v3d_msaa");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_msaa-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object */
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args([
                "driver/src/v3d/v3d_tex.c",
                "driver/src/v3d/v3d_tiling_mesa.c",
                "driver/src/v3d/v3d_frame.c",
                "-lm",
                "-o",
            ])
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
    trampoline!(v3d_frame_alloc_sizes(t: *const V3dTiling, draws: u32, page: u32, ta: *mut u32, ts: *mut u32));
}

/// The real tile rule (driver/src/v3d/v3d_frame.c), each call recorded:
/// the render-target count, MSAA and largest internal bpp the back end
/// asked for, and the tile it got.
fn tiling(rts: u32, msaa: bool, max_bpp: u32, t: *const V3dTiling) {
    // SAFETY: the library filled `t` just before.
    let t = unsafe { *t };
    seen(|s| s.tilings.push(Tiling { rts, msaa, max_bpp, tile: (t.tile_w, t.tile_h) }));
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling(width: u32, height: u32, t: *mut V3dTiling) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, *mut V3dTiling) = unsafe { std::mem::transmute(sym("v3d_frame_tiling")) };
    // SAFETY: as above.
    unsafe { f(width, height, t) };
    tiling(1, false, 0, t);
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_rts(width: u32, height: u32, rts: u32, t: *mut V3dTiling) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, u32, *mut V3dTiling) =
        unsafe { std::mem::transmute(sym("v3d_frame_tiling_rts")) };
    // SAFETY: as above.
    unsafe { f(width, height, rts, t) };
    tiling(rts, false, 0, t);
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_ms(width: u32, height: u32, rts: u32, msaa: bool, t: *mut V3dTiling) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, u32, bool, *mut V3dTiling) =
        unsafe { std::mem::transmute(sym("v3d_frame_tiling_ms")) };
    // SAFETY: as above.
    unsafe { f(width, height, rts, msaa, t) };
    tiling(rts, msaa, 0, t);
}

#[no_mangle]
unsafe extern "C" fn v3d_frame_tiling_bpp(
    width: u32,
    height: u32,
    rts: u32,
    msaa: bool,
    max_bpp: u32,
    t: *mut V3dTiling,
) {
    // SAFETY: the C function's signature, filling the backend's out-parameter.
    let f: unsafe extern "C" fn(u32, u32, u32, bool, u32, *mut V3dTiling) =
        unsafe { std::mem::transmute(sym("v3d_frame_tiling_bpp")) };
    // SAFETY: as above.
    unsafe { f(width, height, rts, msaa, max_bpp, t) };
    tiling(rts, msaa, max_bpp, t);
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

/// The V3D back end with its draw entry watched: what the GL core hands it,
/// then the real `draw_call`'s answer.
unsafe extern "C" fn spy_draw(d: *const GlesDraw) -> i32 {
    // SAFETY: the GL core hands a live draw.
    let dd = unsafe { &*d };
    // SAFETY: the real back end's entry, with the same draw.
    let rc = unsafe { (yakogl_backend_v3d.draw.expect("the V3D draws"))(d) };
    let n = (dd.num_targets.max(1) as usize).min(GLES_MAX_TARGETS);
    seen(|s| {
        s.gl.push(GlSeen {
            draws: dd.index_count != 0,
            targets: dd.targets[..n].iter().map(|t| (t.gpu, t.format)).collect(),
            samples: dd.samples,
            id: (dd.target_id, dd.target_gen),
            ids: dd.target_ids,
            gens: dd.target_gens,
            sample_mask: dd.sample_mask,
            alpha_to_coverage: dd.alpha_to_coverage,
            textures: dd.num_textures,
            index_count: dd.index_count,
            viewport: dd.viewport,
            fs: dd.fs as usize,
            fs_usc: dd.fs_usc_gpu,
            rc,
        })
    });
    rc
}

fn spy_backend() -> &'static yakogl::backend::YakoglBackend {
    let b = yakogl::backend::YakoglBackend { draw: Some(spy_draw), ..yakogl_backend_v3d };
    Box::leak(Box::new(b))
}

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context and back end of the file; the tests take turns and each
/// starts with nothing recorded and nothing pending.
fn context() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = spy_backend();
            assert_eq!(yakogl::backend::init(), 0, "{:?}", seen(|s| s.log.clone()));
            assert!(!context::gl_context_create(8, 8).is_null(), "{:?}", seen(|s| s.log.clone()));
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    seen(|s| *s = Seen::default());
    g
}

/// GL_NO_ERROR, or the first error of the queue (the queue is drained).
fn err() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
}

/* ---- the case ------------------------------------------------------------ */

/// The CTS's FBO size (es3fShaderDerivateTests.cpp FBO_WIDTH, FBO_HEIGHT).
const W: GLsizei = 99;
const H: GLsizei = 133;

#[derive(Clone, Copy, Debug)]
enum Func {
    Dfdx,
    Dfdy,
    Fwidth,
}

/// One case of the msaa4 rows: the function, the data type's GLSL name and
/// swizzle, and the precision.
#[derive(Clone, Copy, Debug)]
struct Case {
    func: Func,
    ty: &'static str,
    comps: usize,
    highp: bool,
}

/// dfdx.texture.msaa4.float_highp, dfdy.texture.msaa4.vec2_mediump,
/// fwidth.texture.msaa4.vec4_mediump.
const CASES: [Case; 3] = [
    Case { func: Func::Dfdx, ty: "float", comps: 1, highp: true },
    Case { func: Func::Dfdy, ty: "vec2", comps: 2, highp: false },
    Case { func: Func::Fwidth, ty: "vec4", comps: 4, highp: false },
];

impl Case {
    fn prec(&self) -> &'static str {
        if self.highp {
            "highp"
        } else {
            "mediump"
        }
    }

    /// TextureDerivateCase::init's fragment template, specialised.
    fn fragment(&self) -> String {
        let func = match self.func {
            Func::Dfdx => "dFdx",
            Func::Dfdy => "dFdy",
            Func::Fwidth => "fwidth",
        };
        let (swizzle, cast) = match self.comps {
            1 => (".x", "vec4(res, 0.0, 0.0, 1.0)"),
            2 => (".xy", "vec4(res, 0.0, 1.0)"),
            _ => ("", "res"),
        };
        let (p, t) = (self.prec(), self.ty);
        format!(
            "#version 300 es\n\
             in highp vec2 v_coord;\n\
             layout(location = 0) out {p} vec4 o_color;\n\
             uniform {p} sampler2D u_sampler;\n\
             uniform {p} {t} u_scale;\n\
             uniform {p} {t} u_bias;\n\
             void main (void)\n\
             {{\n    {p} vec4 tex = texture(u_sampler, v_coord);\n    \
             {p} {t} res = {func}(tex{swizzle}) * u_scale + u_bias;\n    \
             o_color = {cast};\n}}\n"
        )
    }

    /// The texture's value range (init's m_texValueMin/Max).
    fn range(&self) -> ([f32; 4], [f32; 4]) {
        if self.highp {
            ([-97.0, 0.2, 71.0, 74.0], [-13.2, -77.0, 44.0, 76.0])
        } else {
            ([-37.0, 47.0, -7.0, 0.0], [-1.0, 12.0, 7.0, 19.0])
        }
    }

    /// init's u_scale: 0.5 over the derivative of the range.
    fn scale(&self) -> [f32; 4] {
        let (lo, hi) = self.range();
        let (w, h) = (W as f32, H as f32);
        let dw = [w, w, w * 0.5, -w * 0.5];
        let dh = [h, h, h * 0.5, -h * 0.5];
        core::array::from_fn(|c| {
            let (dx, dy) = ((hi[c] - lo[c]) / dw[c], (hi[c] - lo[c]) / dh[c]);
            match self.func {
                Func::Dfdx => 0.5 / dx,
                Func::Dfdy => 0.5 / dy,
                Func::Fwidth => 0.5 / (dx.abs() + dy.abs()),
            }
        })
    }
}

/// genVertexSource(TYPE_FLOAT_VEC2, PRECISION_HIGHP).
const VS: &str = "#version 300 es\n\
                  in highp vec4 a_position;\n\
                  in highp vec2 a_coord;\n\
                  out highp vec2 v_coord;\n\
                  void main (void)\n\
                  {\n    gl_Position = a_position;\n    v_coord = a_coord;\n}\n";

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

/// The case's program, linked, and its texture on unit 1, both current.
struct Prog {
    prog: GLuint,
    tex: GLuint,
}

impl Drop for Prog {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glUseProgram(0);
            glDeleteProgram(self.prog);
            glDeleteTextures(1, &self.tex);
            glActiveTexture(GL_TEXTURE0);
        }
    }
}

fn uloc(p: GLuint, name: &str) -> GLint {
    let n = CString::new(name).unwrap();
    // SAFETY: a linked program and a NUL-terminated name.
    unsafe { glGetUniformLocation(p, n.as_ptr()) }
}

/// Link the case's program, upload its gradient texture (RGBA32F for
/// highp, RGBA16F for mediump; given as GL_FLOAT texels, which ES 3.0 table
/// 3.2 allows for both) and set the state setupRenderState sets.
fn prepare(case: &Case) -> Prog {
    let v = shader(GL_VERTEX_SHADER, VS);
    let f = shader(GL_FRAGMENT_SHADER, &case.fragment());
    let (lo, hi) = case.range();
    let mut texels = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let (xf, yf) = ((x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32);
            let s = [xf + yf / 2.0, yf + xf / 2.0, (xf + yf) / 2.0, 1.0 - (xf + yf) / 2.0];
            texels.extend((0..4).map(|c| lo[c] + (hi[c] - lo[c]) * s[c]));
        }
    }
    let internal = if case.highp { GL_RGBA32F } else { GL_RGBA16F };
    let scale = case.scale();
    let bias = [0.0f32; 4];
    let prog;
    let mut tex = 0;
    // SAFETY: plain GL calls; `texels` holds W*H RGBA floats and outlives the upload.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glBindAttribLocation(p, 1, c"a_coord".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{case:?} links");
        glUseProgram(p);
        prog = p;
        glActiveTexture(GL_TEXTURE1);
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, W, H, 0, GL_RGBA, GL_FLOAT, texels.as_ptr() as *const c_void);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glUniform1i(uloc(p, "u_sampler"), 1);
        match case.comps {
            1 => {
                glUniform1f(uloc(p, "u_scale"), scale[0]);
                glUniform1f(uloc(p, "u_bias"), bias[0]);
            }
            2 => {
                glUniform2fv(uloc(p, "u_scale"), 1, scale.as_ptr());
                glUniform2fv(uloc(p, "u_bias"), 1, bias.as_ptr());
            }
            _ => {
                glUniform4fv(uloc(p, "u_scale"), 1, scale.as_ptr());
                glUniform4fv(uloc(p, "u_bias"), 1, bias.as_ptr());
            }
        }
        glHint(GL_FRAGMENT_SHADER_DERIVATIVE_HINT, GL_DONT_CARE);
    }
    assert_eq!(err(), GL_NO_ERROR, "{case:?}: the program and texture state");
    Prog { prog, tex }
}

struct Fbo {
    fb: GLuint,
    rb: GLuint,
}

impl Drop for Fbo {
    fn drop(&mut self) {
        // SAFETY: names this test made.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fb);
            glDeleteRenderbuffers(1, &self.rb);
        }
    }
}

/// A bound, complete 99x133 framebuffer of one RGBA8 renderbuffer of
/// `samples` samples on colour attachment 0 (the CTS's `fbo`/`rbo`).
fn framebuffer(samples: GLsizei) -> Fbo {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls on names made here.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, GL_RGBA8, W, H);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        assert_eq!(err(), GL_NO_ERROR, "{samples} samples of RGBA8 {W}x{H}");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{samples} samples");
        let mut got = -1;
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut got);
        assert_eq!(got, samples, "the renderbuffer's own count");
    }
    Fbo { fb, rb }
}

/// The CTS's clear and draw (two triangles, six u16 indices, client
/// arrays), flushed; what the back end was handed for the draw, and what
/// the job builder recorded.
fn clear_and_draw() -> (GlSeen, Seen) {
    static POS: [f32; 16] = [-1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    /* coordMin 0, coordMax 1 */
    static COORD: [f32; 16] = [0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.5, 0.5, 1.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0, 0.0];
    static IDX: [u16; 6] = [0, 2, 1, 2, 3, 1];
    seen(|s| *s = Seen::default());
    // SAFETY: the arrays are static and outlive the draw.
    unsafe {
        glClearColor(0.125, 0.25, 0.5, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glDisable(GL_DITHER);
        glViewport(0, 0, W, H);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 16, POS.as_ptr() as *const c_void);
        glVertexAttribPointer(1, 4, GL_FLOAT, 0, 16, COORD.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glEnableVertexAttribArray(1);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, IDX.as_ptr() as *const c_void);
        glFinish();
    }
    let s = seen(core::mem::take);
    assert_eq!(err(), GL_NO_ERROR, "{:?}", s.log);
    let d = s.gl.iter().rev().find(|d| d.draws).cloned().expect("the draw reached the back end");
    (d, s)
}

/// The CTS's resolve and read-back: a fresh single-sample 99x133 RGBA8
/// renderbuffer, the blit into it (GL_NEAREST) and glReadPixels from it.
/// The GL errors of the blit and of the read.
fn resolve_and_read(read: &Fbo) -> (GLenum, GLenum) {
    let dst = framebuffer(0);
    let mut px = vec![0u8; (W * H * 4) as usize];
    // SAFETY: plain GL calls on names this test made; `px` is W*H RGBA bytes.
    unsafe {
        glBindFramebuffer(GL_READ_FRAMEBUFFER, read.fb);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
        while glGetError() != GL_NO_ERROR {}
        glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        let blit = err();
        glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb);
        glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        (blit, err())
    }
}

/// One case at 4x: the draw the V3D is handed, the job it makes, the
/// resolve and the read-back.
fn expect_4x_case(case: &Case) {
    let _g = context();
    let fbo = framebuffer(4);
    let mut samples = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(GL_SAMPLES, &mut samples) };
    assert_eq!(samples, 4, "GL_SAMPLES of the bound 4x framebuffer");
    let prog = prepare(case);
    let (d, s) = clear_and_draw();
    assert_eq!((d.samples, d.targets.len(), d.rc), (4, 1, 0), "{case:?}: {:?}", s.log);
    assert_eq!(d.targets[0].1, GLES_SURF_RGBA8888, "{case:?}: the RGBA8 renderbuffer");
    assert!(d.ids[0] != 0 && d.gens[0] != 0, "{case:?}: the renderbuffer's identity: {d:?}");
    assert_eq!(d.id, (d.ids[0], d.gens[0]), "target_id is targets[0]'s");
    assert_eq!((d.sample_mask, d.alpha_to_coverage), (0xf, false), "{case:?}: every sample, no coverage");
    assert!(d.textures >= 1, "{case:?}: the gradient texture is bound: {d:?}");
    assert_eq!(d.index_count, 6, "{case:?}: two triangles");
    assert_eq!(d.viewport, [0, 0, W, H]);
    assert_eq!(s.draws, vec![6], "{case:?}: one draw of six vertices: {:?}", s.log);

    /* the job: Mesa's shape for one RGBA8 cbuf of 4 samples */
    assert_eq!(s.jobs.len(), 1, "{case:?}: one job: {:?}", s.log);
    let t = s.jobs[0];
    assert!(t.msaa, "{case:?}: multisample_mode_4x: {t:?}");
    assert_eq!((t.width, t.height, t.rts.max(1)), (W as u32, H as u32, 1), "{t:?}");
    let l = yakogl::msaa_hw::v3d::ms_layout(W as u32, H as u32, 4).expect("a 4x layout of 99x133");
    assert!(t.ms_address != 0 && t.ms_address % 4096 == 0, "{case:?}: the RT's own sample buffer: {t:?}");
    assert_eq!(t.ms_height_in_ub, l.height_in_ub, "{case:?}: laid out at 4 bytes a sample, twice the size");
    assert!(t.address != 0, "{case:?}: the raster target, the resolve store: {t:?}");
    assert_ne!(t.address, t.ms_address, "the samples are not the resolved image");
    let tiling = *s.tilings.iter().rev().find(|t| t.msaa).expect("the job asked the tile rule at 4x");
    assert_eq!((tiling.rts, tiling.tile), (1, (32, 32)), "{case:?}: v3d_choose_tile_size: {tiling:?}");
    let c = s.clears.last().expect("the job ended");
    assert!(!c.load_rt0, "{case:?}: cleared, nothing loaded: {c:?}");
    let [r, g, b, a] = c.rgba8.to_le_bytes();
    assert_eq!((r, g, a), (0x20, 0x40, 0xff), "{case:?}: the clear colour, RGBA: {:#x}", c.rgba8);
    assert!(b == 0x7f || b == 0x80, "{case:?}: 0.5 of blue: {:#x}", c.rgba8);

    let (blit, read) = resolve_and_read(&fbo);
    assert_eq!((blit, read), (GL_NO_ERROR, GL_NO_ERROR), "{case:?}: the resolve blit and the read-back");
    drop(prog);
}

/// dFdx(float), highp: RGBA32F texture.
#[test]
fn dfdx_texture_msaa4_float_highp() {
    expect_4x_case(&CASES[0]);
}

/// dFdy(vec2), mediump: RGBA16F texture.
#[test]
fn dfdy_texture_msaa4_vec2_mediump() {
    expect_4x_case(&CASES[1]);
}

/// fwidth(vec4), mediump: RGBA16F texture.
#[test]
fn fwidth_texture_msaa4_vec4_mediump() {
    expect_4x_case(&CASES[2]);
}

/// The fragment shader of the 4x draw is the 1x one: the same program drawn
/// into a single-sample 99x133 RGBA8 FBO and then into the 4x one is handed
/// the same compiled shader and code. Mesa's v3d keys `msaa` for the 4x job
/// but gives this shader the same code (the derivatives are FDX/FDY of the
/// quad at any sample count); a variant here would be the departure.
#[test]
fn the_fragment_shader_is_the_single_sample_one() {
    for case in &CASES {
        let _g = context();
        let prog = prepare(case);
        let one = framebuffer(0);
        let (d1, s1) = clear_and_draw();
        assert_eq!((d1.samples, d1.rc), (1, 0), "{case:?}: {:?}", s1.log);
        assert!(!s1.jobs.last().expect("a job").msaa);
        drop(one);
        let four = framebuffer(4);
        let (d4, s4) = clear_and_draw();
        assert_eq!((d4.samples, d4.rc), (4, 0), "{case:?}: {:?}", s4.log);
        assert!(s4.jobs.last().expect("a job").msaa);
        assert!(d1.fs != 0 && d1.fs_usc != 0, "{case:?}: a fragment shader: {d1:?}");
        assert_eq!((d4.fs, d4.fs_usc), (d1.fs, d1.fs_usc), "{case:?}: no 4x variant of the shader");
        drop(four);
        drop(prog);
    }
}
