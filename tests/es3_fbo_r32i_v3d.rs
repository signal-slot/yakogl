// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! V3D 4.2 (Raspberry Pi 4, reTerminal CM4): R32I and R32UI colour targets
//! (dEQP-GLES3 `fbo.render.recreate_color.rbo_r32{i,ui}_depth_stencil_rbo_depth24_stencil8`).
//! HOST-ONLY: no GPU runs and no picture is read.
//!
//! The board facts (reTerminal slices
//! `tools/cts/log/2026-12-14-reterminal-gles3-d23072f9-fboorder1` to `-fboorder7`):
//! the R32I case fails alone (O1), and after it, or after the R32UI one (O6),
//! the 24 depth/stencil `fbo.render` cases that pass alone
//! (`2026-12-13-reterminal-gles3-44a4ad06-fbods`) all fail (O2); RGBA8 (O7) and
//! the 16-bit integer and float targets before it (O3) neither fail nor leak.
//!
//! The cause, found by this file's replay of the case. The case clears the
//! stencil in a scissor box (`ctx.clearStencil(1); ctx.clear(STENCIL)`), which
//! the V3D draws as the clear quad with its colour mask 0. That quad took the
//! float clear program (`gl_FragColor`), whose colour leaves the QPU as two
//! f16-pair words under the TLB's default config (no TLBU write: F16, vec4,
//! RT 0) -- into a render target of internal type 32I or 32UI. Mesa never
//! issues that: it compiles every fragment shader for the formats it draws
//! into and sets `f32_color_rb` for every pure integer format
//! (v3d_program.c:700-704), so each colour write to an integer RT, a masked
//! one included, is the 32-bit write (`vir_emit_tlb_color_write`, TLBU with
//! TLB_TYPE_F32_COLOR, one word a component, nir_to_vir.c:1953-2021). The
//! application's draws of the case are `ivec4` / `uvec4` outputs and already
//! were. The fix gives the quad the integer clear program wherever RT 0
//! takes 32-bit writes (`backend.rs` `rt_writes_32b`). One more divergence
//! from Mesa for these targets goes with it: a load of an integer RT no
//! longer forces alpha to 1 (Mesa's `util_format_has_alpha1`, v3dx_rcl.c:99,
//! is false for every integer format; an R32I pixel has no alpha word).
//!
//! What this checks, through the GL core, the real V3D back end and the REAL
//! job builder (`driver/src/v3d/v3d_job.c` with the frame and texture code,
//! built with `cc` and loaded with `dlopen`), on the lists each kick submits:
//!
//! 1. Render-target config: TILE_RENDERING_MODE_CFG_COLOR RT 0 is 32 bpp,
//!    internal type 32I / 32UI, clamp INT, as Mesa's format table and
//!    `v3d_setup_render_target` give; COMMON's maximum bpp is 32.
//! 2. Clear packets: CLEAR_COLORS_PART1 alone (a 32-bpp RT, v3dx_rcl.c:833-860),
//!    the low word the clear's red (the case clears to (1, 0, 0, 1), so the
//!    next 24 bits, which take the green, are 0 as Mesa's are).
//! 3. The tile list: the store and any load of RT 0 in R32I / R32UI, no
//!    "Force alpha 1".
//! 4. The fragment TLB writes of every draw into the target, the scissored
//!    stencil clear included: one TLBU write with Mesa's 32-bit config for an
//!    `ivec4` (`tlb_config_32b(0, 4)`) and three TLB writes; no f16 pair.
//! 5. Defect 2: the RGBA8 + D24S8 case after the R32I or R32UI case gets
//!    exactly the lists, programs and uniforms a fresh context gives it (each
//!    run in a process of its own, addresses compared by where they first
//!    appear).
//!
//! What no host test can see: what the silicon's TLB did with the f16 words.
//! That is the board's (the fboorder images O1, O2 and O6, and tree image FB4).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test es3_fbo_r32i_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-v3d", not(feature = "report-es2")))]
// The 4.2 table these tests drive (yakogl_backend_v3d) is not in a gpu-v3d71
// build, which has the 7.1 table instead (src/v3d/backend.rs).
#![cfg(not(feature = "gpu-v3d71"))]
/* the trampolines take the C functions' parameter lists as they are */
#![allow(clippy::too_many_arguments)]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, MutexGuard, Once, OnceLock};
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
use yakogl::shaderc::online::v3d::decode::decode as qpu_decode;
use yakogl::shaderc::online::v3d::isa::Instr;
use yakogl::shaderc::online::v3d::select::tlb_config_32b;
use yakogl::v3d::backend::yakogl_backend_v3d;
use yakogl::v3d::ffi::*;
use yakogl::v3d::kick::V3dKick;

/* ---- the real job builder and layout code, built with cc ------------------ */

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// `driver/src/v3d/v3d_job.c`, `v3d_frame.c`, `v3d_tex.c` and the Mesa
/// tiling, as a shared object of this test's own, reached through the
/// handle only (RTLD_LOCAL, `-Bsymbolic`: its own calls stay inside it).
fn lib() -> *mut c_void {
    static L: OnceLock<usize> = OnceLock::new();
    *L.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_fbo_r32i_v3d");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_job-{}.so", std::process::id()));
        /* the compiler's own temporary files next to the object */
        let st = Command::new("cc")
            .current_dir(&root)
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror", "-Wl,-Bsymbolic"])
            .args(["-Idriver/src/v3d", "-Idriver/src/v3d/generated"])
            .args(["-Ithird_party/mesa-26.2.1/src/broadcom", "-Ithird_party/mesa-26.2.1/src"])
            .arg("-Ithird_party/mesa-26.2.1/include")
            .args(["driver/src/v3d/v3d_job.c", "driver/src/v3d/v3d_frame.c"])
            .args(["driver/src/v3d/v3d_tex.c", "driver/src/v3d/v3d_tiling_mesa.c", "-lm", "-o"])
            .arg(&so)
            .status()
            .expect("cc runs");
        assert!(st.success(), "the V3D job builder builds");
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the job builder loads");
        let _ = std::fs::remove_file(&so);
        h as usize
    }) as *mut c_void
}

fn sym(name: &str) -> *mut c_void {
    let c = CString::new(name).unwrap();
    // SAFETY: a handle `lib` made and a NUL-terminated name.
    let p = unsafe { dlsym(lib(), c.as_ptr()) };
    assert!(!p.is_null(), "{name} in the job builder");
    p
}

/// The trampolines: the library's `extern "C"` functions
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

    trampoline!(v3d_job_begin(j: *mut V3dJob, t: *const V3dJobTarget, bcl: *mut V3dCl, rcl: *mut V3dCl, ind: *mut V3dCl) -> bool);
    trampoline!(v3d_job_end(j: *mut V3dJob, c: *const V3dJobClear, tile_list_start: *mut u32, tile_list_end: *mut u32) -> bool);
    trampoline!(v3d_frame_tiling(width: u32, height: u32, t: *mut V3dTiling));
    trampoline!(v3d_frame_tiling_rts(width: u32, height: u32, rts: u32, t: *mut V3dTiling));
    trampoline!(v3d_frame_tiling_ms(width: u32, height: u32, rts: u32, msaa: bool, t: *mut V3dTiling));
    trampoline!(v3d_frame_tiling_bpp(width: u32, height: u32, rts: u32, msaa: bool, max_bpp: u32, t: *mut V3dTiling));
    trampoline!(v3d_frame_alloc_sizes(t: *const V3dTiling, draws: u32, page_size: u32, tile_alloc_size: *mut u32, tile_state_size: *mut u32));
    trampoline!(v3d_tex_layout(width: u32, height: u32, levels: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_layout_msaa(width: u32, height: u32, cpp: u32, l: *mut V3dTexLayout) -> bool);
    trampoline!(v3d_tex_store_level(image: *mut u8, l: *const V3dTexLayout, level: u32, src: *const u8, src_stride: u32));
    trampoline!(v3d_tex_tfu_pack(l: *const V3dTexLayout, ttype: u32, src_gpu: u32, src_stride: u32, dst_gpu: u32,
                                 j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_tfu_pack_mipmap(l: *const V3dTexLayout, ttype: u32, image_gpu: u32, j: *mut V3dTexTfuJob) -> bool);
    trampoline!(v3d_tex_layer_stride(l: *const V3dTexLayout) -> u32);
    trampoline!(v3d_tex_layers_size(l: *const V3dTexLayout, layers: u32, out: *mut u32) -> bool);
    trampoline!(v3d_tex_store_box(image: *mut u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                  src: *const u8, src_stride: u32) -> bool);
    trampoline!(v3d_tex_load_box(image: *const u8, l: *const V3dTexLayout, level: u32, x: u32, y: u32, w: u32, h: u32,
                                 dst: *mut u8, dst_stride: u32) -> bool);
    trampoline!(v3d_tex_state_from_layout(s: *mut V3dTexState, l: *const V3dTexLayout));
    trampoline!(v3d_tex_pack_state(out: *mut u8, s: *const V3dTexState) -> bool);
    trampoline!(v3d_tex_pack_sampler(out: *mut u8, s: *const V3dSampler) -> bool);
    trampoline!(v3d_tex_pack_sampler_compare(out: *mut u8, s: *const V3dSampler, compare_op: u32) -> bool);
}

/// What the job builder is handed for one draw, beside what it packs: the
/// draw's state, and its fragment program as the QPU fetches it.
#[derive(Clone, Debug)]
struct SeenDraw {
    st: V3dJobState,
    /// The fragment program's words, from its code address to the end of
    /// the allocation that holds it.
    fs_code: Vec<u64>,
    fs_uniforms: Vec<V3dUniform>,
    fs_storage: Vec<u32>,
    tmu: Vec<V3dJobTmu>,
    count: u32,
}

/// `n` items at `p`, or none.
fn items<T: Copy>(p: *const T, n: u32) -> Vec<T> {
    if p.is_null() || n == 0 {
        Vec::new()
    } else {
        // SAFETY: the draw's `n` items, live for the call.
        unsafe { std::slice::from_raw_parts(p, n as usize) }.to_vec()
    }
}

#[no_mangle]
unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, layout: *mut c_void) -> i32 {
    // SAFETY: the backend passes a live draw; its state and programs live for the call.
    let (st, fs, d0) = unsafe { (*(*d).st, *(*d).fs, &*d) };
    let rec = SeenDraw {
        st,
        fs_code: with_platform(|p| words_from(p, fs.code)),
        fs_uniforms: items(fs.uniforms, fs.num_uniforms),
        fs_storage: items(d0.fs_storage.words, d0.fs_storage.count),
        tmu: items(d0.tmu, d0.num_tmu),
        count: d0.count,
    };
    with_platform(|p| p.draws.push(rec));
    // SAFETY: the C function's own signature, as src/v3d/ffi.rs declares it.
    let f: unsafe extern "C" fn(*mut V3dJob, *const V3dJobDraw, *mut c_void) -> i32 =
        unsafe { std::mem::transmute(sym("v3d_job_draw")) };
    // SAFETY: the library's call, passed on.
    let rc = unsafe { f(j, d, layout) };
    if rc != V3D_JOB_OK {
        /* not in the job: not one of its draws */
        with_platform(|p| p.draws.pop());
    }
    rc
}

/* ---- the platform: a first-fit heap, jobs that finish at once ------------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

/// One kick as submitted: its render control list, the generic tile list
/// that list branches to, its binning control list, and the draws the job
/// builder took for it.
#[derive(Clone, Debug, Default)]
struct Kick {
    rcl: Vec<u8>,
    tile: Vec<u8>,
    bcl: Vec<u8>,
    draws: Vec<SeenDraw>,
}

#[derive(Default)]
struct Platform {
    allocs: BTreeMap<u64, Alloc>,
    kicks: Vec<Kick>,
    /// The draws taken since the last kick.
    draws: Vec<SeenDraw>,
    log: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

const HEAP_BASE: u64 = 0x0100_0000;

/// `gpu .. gpu + n` as bytes, when one allocation holds it all.
fn bytes_at(p: &Platform, gpu: u64, n: usize) -> Option<Vec<u8>> {
    let (base, a) = p.allocs.range(..=gpu).next_back()?;
    let lo = (gpu - base) as usize;
    // SAFETY: the allocation owns `size` bytes behind its u64 backing.
    let all = unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u8, a.size) };
    all.get(lo..lo.checked_add(n)?).map(|s| s.to_vec())
}

/// The 64-bit words from `gpu` to the end of the allocation that holds it.
fn words_from(p: &Platform, gpu: u32) -> Vec<u64> {
    let Some((base, a)) = p.allocs.range(..=u64::from(gpu)).next_back() else { return Vec::new() };
    let lo = (u64::from(gpu) - base) as usize;
    let n = a.size.saturating_sub(lo) / 8;
    let bytes = bytes_at(p, u64::from(gpu), n * 8).unwrap_or_default();
    bytes.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c)).collect()
}

/// A first-fit heap over the address space, as a board heap reuses what was
/// freed: the replay's addresses move as the board's would.
unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        if size == 0 || size > 256 << 20 {
            return -12;
        }
        let need = (size as u64).div_ceil(4096) * 4096;
        let mut at = 0u64;
        for (&b, a) in p.allocs.iter() {
            if b - HEAP_BASE >= at + need {
                break;
            }
            at = at.max(b - HEAP_BASE + (a.size as u64).div_ceil(4096) * 4096);
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = HEAP_BASE + at;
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

/// A kick: keep its lists (the tile list through the RCL's branch to it).
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<V3dKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live V3dKick of that size.
    let k = unsafe { *(kick as *const V3dKick) };
    with_platform(|p| {
        let list = |lo: u32, hi: u32| bytes_at(p, u64::from(lo), hi.saturating_sub(lo) as usize).unwrap_or_default();
        let rcl = list(k.rcl_start, k.rcl_end);
        let bcl = list(k.bcl_start, k.bcl_end);
        let tile = decode(&rcl)
            .iter()
            .find(|d| d.name == "Start Address of Generic Tile List")
            .map(|d| list(d.get("start") as u32, d.get("end") as u32))
            .unwrap_or_default();
        let draws = core::mem::take(&mut p.draws);
        p.kicks.push(Kick { rcl, tile, bcl, draws });
        p.kicks.len() as i64
    })
}

unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.kicks.len() as i64)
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
    with_platform(|p| p.log.push(s));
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

/* ---- the context ---------------------------------------------------------- */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context and back end of the module (a 128x128 window, dEQP's
/// case size); the tests take turns and each starts with nothing recorded
/// and nothing pending.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the module.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", with_platform(|p| p.log.clone()));
            assert!(!context::gl_context_create(128, 128).is_null(), "{:?}", with_platform(|p| p.log.clone()));
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with_platform(|p| {
        p.kicks.clear();
        p.draws.clear();
        p.log.clear();
    });
    g
}

/// The kicks since the rig was taken, after a glFinish.
fn kicks() -> Vec<Kick> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    with_platform(|p| core::mem::take(&mut p.kicks))
}

fn err() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
}

/* ---- Mesa's packet definitions, read from v3d_packet.xml ------------------ */

const XML: &str = "third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml";

struct Field {
    name: String,
    start: u32,
    size: u32,
    address: bool,
}

struct Pkt {
    code: u8,
    name: String,
    /// The `sub-id` field's default (the `Tile Rendering Mode Cfg` family), if any.
    sub_id: Option<u8>,
    fields: Vec<Field>,
    /// Bytes with the opcode byte.
    size: usize,
}

fn attr(line: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let at = line.find(&key)? + key.len();
    let end = line[at..].find('"')?;
    Some(line[at..at + end].to_string())
}

/// The V3D 4.2 packets: those with no `min_ver` above 42 (the 7.1 twins share
/// codes and names).
fn packets() -> &'static [Pkt] {
    static P: OnceLock<Vec<Pkt>> = OnceLock::new();
    P.get_or_init(|| {
        let text = std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(XML))
            .expect("Mesa's v3d_packet.xml");
        let mut out: Vec<Pkt> = Vec::new();
        let mut cur: Option<Pkt> = None;
        for line in text.lines() {
            let l = line.trim();
            if l.starts_with("<packet ") {
                let v71 = attr(l, "min_ver").is_some_and(|v| v.parse::<u32>().unwrap() > 42);
                let p = Pkt {
                    code: attr(l, "code").map(|c| c.parse().unwrap()).unwrap_or(0),
                    name: attr(l, "name").unwrap(),
                    sub_id: None,
                    fields: Vec::new(),
                    size: 1,
                };
                if l.ends_with("/>") {
                    if !v71 {
                        out.push(p);
                    }
                } else if v71 {
                    /* a 7.1 packet: its fields are read into a throwaway */
                    cur = Some(Pkt { code: 255, ..p });
                } else {
                    cur = Some(p);
                }
            } else if l.starts_with("<field ") {
                if let Some(p) = cur.as_mut() {
                    let name = attr(l, "name").unwrap();
                    let size: u32 = attr(l, "size").unwrap().parse().unwrap();
                    let start: u32 = attr(l, "start").unwrap().parse().unwrap();
                    if name == "sub-id" {
                        p.sub_id = attr(l, "default").map(|d| d.parse().unwrap());
                    }
                    p.size = p.size.max(1 + (start + size).div_ceil(8) as usize);
                    let address = attr(l, "type").as_deref() == Some("address");
                    p.fields.push(Field { name, start, size, address });
                }
            } else if l.starts_with("</packet>") {
                if let Some(p) = cur.take() {
                    if p.code != 255 {
                        out.push(p);
                    }
                }
            }
        }
        out
    })
}

fn pkt(name: &str) -> &'static Pkt {
    let mut it = packets().iter().filter(|p| p.name == name);
    let p = it.next().unwrap_or_else(|| panic!("{XML}: no 4.2 packet \"{name}\""));
    assert!(it.next().is_none(), "{XML}: \"{name}\" twice");
    p
}

/// One decoded packet: its Mesa name and the bytes after the opcode.
#[derive(Clone, Debug)]
struct Dec {
    name: &'static str,
    data: Vec<u8>,
}

impl Dec {
    fn field(&self, f: &Field) -> u64 {
        let mut v: u128 = 0;
        for (i, b) in self.data.iter().enumerate().take(16) {
            v |= (*b as u128) << (8 * i);
        }
        ((v >> f.start) & ((1u128 << f.size) - 1)) as u64
    }

    /// Field `field` of this packet, bit `start` counted from the byte after the opcode.
    fn get(&self, field: &str) -> u64 {
        let p = pkt(self.name);
        let f = p
            .fields
            .iter()
            .find(|f| f.name == field)
            .unwrap_or_else(|| panic!("{XML}: \"{}\" has no field \"{field}\"", self.name));
        self.field(f)
    }
}

/// Walk a control list from its opcode bytes: the packet sizes are the XML's.
fn decode(bytes: &[u8]) -> Vec<Dec> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let code = bytes[at];
        let cands: Vec<&Pkt> = packets().iter().filter(|p| p.code == code).collect();
        assert!(!cands.is_empty(), "opcode {code} at byte {at}: not a 4.2 packet in {XML}");
        let size = cands[0].size;
        for c in &cands {
            assert_eq!(c.size, size, "{XML}: opcode {code} has packets of different sizes");
        }
        let p = if cands.len() == 1 {
            cands[0]
        } else {
            let sub = bytes[at + 1] & 0xf;
            cands.iter().find(|c| c.sub_id == Some(sub)).unwrap_or_else(|| panic!("opcode {code} sub-id {sub}"))
        };
        assert!(at + size <= bytes.len(), "packet \"{}\" runs past the list", p.name);
        out.push(Dec { name: &p.name, data: bytes[at + 1..at + size].to_vec() });
        at += size;
    }
    out
}

fn named<'a>(list: &'a [Dec], name: &str) -> Vec<&'a Dec> {
    list.iter().filter(|d| d.name == name).collect()
}

/* ---- the dEQP case ---------------------------------------------------------- */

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

fn link(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "{vs}{fs} did not link");
        glDeleteShader(v);
        glDeleteShader(f);
        p
    }
}

/// dEQP's `Texture2DShader` and `FlatColorShader` (es3fFboTestUtil.cpp),
/// one sampler.
const TEX_VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec2 a_coord;\nout highp vec2 v_coord;\n\
                      void main(void)\n{\n    gl_Position = a_position;\n    v_coord = a_coord;\n}\n";
const FLAT_VS: &str =
    "#version 300 es\nin highp vec4 a_position;\nvoid main (void)\n{\n    gl_Position = a_position;\n}\n";

fn tex_fs(sampler: &str, out: &str) -> String {
    format!(
        "#version 300 es\nlayout(location = 0) out highp {out} o_color0;\nin highp vec2 v_coord;\n\
         uniform highp {sampler} u_sampler0;\nuniform highp vec4 u_texScale0;\nuniform highp vec4 u_texBias0;\n\
         uniform highp vec4 u_outScale0;\nuniform highp vec4 u_outBias0;\n\nvoid main (void)\n{{\n\
         \x20   highp vec4 out0 = vec4(0.0);\n\tout0 += vec4(texture(u_sampler0, v_coord)) * u_texScale0 + u_texBias0;\n\
         \x20   o_color0 = {out}(out0 * u_outScale0 + u_outBias0);\n}}\n"
    )
}

fn flat_fs(out: &str) -> String {
    format!(
        "#version 300 es\nuniform highp vec4 u_color;\nlayout(location = 0) out highp {out} o_color;\n\
         void main (void)\n{{\n    o_color = {out}(u_color);\n}}\n"
    )
}

fn uniform4(p: GLuint, name: &str, v: [f32; 4]) {
    let c = CString::new(name).unwrap();
    // SAFETY: plain GL calls; a NUL-terminated name and four floats.
    unsafe { glUniform4fv(glGetUniformLocation(p, c.as_ptr()), 1, v.as_ptr()) };
}

/// `sglr::drawQuadWithClientPointers`: two triangles of an indexed quad.
fn draw_quad(p: GLuint, p0: [f32; 3], p1: [f32; 3]) {
    let hz = (p0[2] + p1[2]) * 0.5;
    let pos = [p0[0], p0[1], p0[2], 1.0, p0[0], p1[1], hz, 1.0, p1[0], p0[1], hz, 1.0, p1[0], p1[1], p1[2], 1.0f32];
    let coord = [0.0f32, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0];
    let idx = [0u16, 1, 2, 2, 1, 3];
    // SAFETY: the arrays outlive the draw, which reads them before returning.
    unsafe {
        glUseProgram(p);
        let pl = glGetAttribLocation(p, c"a_position".as_ptr()) as GLuint;
        let cl = glGetAttribLocation(p, c"a_coord".as_ptr());
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glEnableVertexAttribArray(pl);
        glVertexAttribPointer(pl, 4, GL_FLOAT, 0, 0, pos.as_ptr() as *const c_void);
        if cl >= 0 {
            glEnableVertexAttribArray(cl as GLuint);
            glVertexAttribPointer(cl as GLuint, 2, GL_FLOAT, 0, 0, coord.as_ptr() as *const c_void);
        }
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        glDisableVertexAttribArray(pl);
        if cl >= 0 {
            glDisableVertexAttribArray(cl as GLuint);
        }
        glUseProgram(0);
    }
}

/// A 64x64 GL_RGB texture under `name`, bound without glGenTextures as
/// dEQP's `createQuadsTex2D` / `createMetaballsTex2D` bind it.
fn rgb_tex(name: GLuint, seed: u8) {
    let data: Vec<u8> = (0..64 * 64 * 3).map(|i| (i as u8).wrapping_mul(seed)).collect();
    // SAFETY: plain GL calls; `data` is 64x64 RGB bytes.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, name);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            GL_RGB as GLint,
            64,
            64,
            0,
            GL_RGB,
            GL_UNSIGNED_BYTE,
            data.as_ptr() as *const c_void,
        );
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
    }
}

/// A colour format of the case: its internal format, the fragment output
/// and sampler types, the scale and bias dEQP puts the colour into its range
/// with (`getTextureFormatInfo`), and the V3D output image and internal type.
#[derive(Clone, Copy, Debug)]
struct Fmt {
    ifmt: GLenum,
    out: &'static str,
    sampler: &'static str,
    scale: [f32; 4],
    bias: [f32; 4],
    output: u32,
    internal_type: u32,
}

const R32I: Fmt = Fmt {
    ifmt: GL_R32I,
    out: "ivec4",
    sampler: "isampler2D",
    scale: [4294967295.0; 4],
    bias: [-2147483648.0; 4],
    output: V3D_OUTPUT_IMAGE_FORMAT_R32I,
    internal_type: V3D_INTERNAL_TYPE_32I,
};
const R32UI: Fmt = Fmt {
    ifmt: GL_R32UI,
    out: "uvec4",
    sampler: "usampler2D",
    scale: [4294967295.0; 4],
    bias: [0.0; 4],
    output: V3D_OUTPUT_IMAGE_FORMAT_R32UI,
    internal_type: V3D_INTERNAL_TYPE_32UI,
};
const RGBA8: Fmt = Fmt {
    ifmt: GL_RGBA8,
    out: "vec4",
    sampler: "sampler2D",
    scale: [1.0; 4],
    bias: [0.0; 4],
    output: V3D_OUTPUT_IMAGE_FORMAT_RGBA8,
    internal_type: V3D_INTERNAL_TYPE_8,
};

/// glClearBuffer{f,i,ui}v of draw buffer 0 with `c` in the format's class
/// (es3fFboTestUtil.cpp `clearColorBuffer`).
fn clear_color_buffer(f: &Fmt, c: [f32; 4]) {
    // SAFETY: plain GL calls; four values each.
    unsafe {
        match f.out {
            "ivec4" => glClearBufferiv(GL_COLOR, 0, c.map(|x| x as i32).as_ptr()),
            "uvec4" => glClearBufferuiv(GL_COLOR, 0, c.map(|x| x as u32).as_ptr()),
            _ => glClearBufferfv(GL_COLOR, 0, c.as_ptr()),
        }
    }
}

/// `FboRenderCase::iterate` + `RecreateBuffersTest::render` (es3fFboRenderTest.cpp)
/// for a 128x128 framebuffer with a D24S8 renderbuffer: `recreate_color` of a
/// colour renderbuffer of `f` (`color_tex` false, `recreate` GL_COLOR_BUFFER_BIT),
/// or `recreate_depth_stencil` of an RGBA8 texture (`color_tex` true, `recreate`
/// GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT), then the objects deleted as
/// `sglr::GLContext`'s destructor deletes them.
fn recreate_case(f: &Fmt, color_tex: bool, recreate: GLenum) {
    let fs_out = if color_tex { "vec4" } else { f.out };
    // SAFETY: plain GL calls; every pointer is to a live local.
    unsafe {
        glViewport(0, 0, 128, 128);
        glClearColor(0.125, 0.25, 0.5, 1.0);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        let to_fbo = link(TEX_VS, &tex_fs("sampler2D", fs_out));
        let from_fbo = link(TEX_VS, &tex_fs(if color_tex { "sampler2D" } else { f.sampler }, "vec4"));
        let flat = link(FLAT_VS, &flat_fs(fs_out));
        rgb_tex(2, 3);
        rgb_tex(1, 7);
        let mut fbo = 0;
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        let mut col = 0;
        if color_tex {
            glGenTextures(1, &mut col);
            glBindTexture(GL_TEXTURE_2D, col);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA8 as GLint,
                128,
                128,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                core::ptr::null(),
            );
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, col, 0);
        } else {
            glGenRenderbuffers(1, &mut col);
            glBindRenderbuffer(GL_RENDERBUFFER, col);
            glRenderbufferStorage(GL_RENDERBUFFER, f.ifmt, 128, 128);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, col);
        }
        let mut ds = 0;
        glGenRenderbuffers(1, &mut ds);
        glBindRenderbuffer(GL_RENDERBUFFER, ds);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 128, 128);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
        assert_eq!(err(), GL_NO_ERROR);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        for p in [to_fbo, from_fbo] {
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"u_sampler0".as_ptr()), 0);
            uniform4(p, "u_texScale0", [1.0; 4]);
            uniform4(p, "u_texBias0", [0.0; 4]);
            uniform4(p, "u_outScale0", if p == to_fbo { f.scale } else { [1.0; 4] });
            uniform4(p, "u_outBias0", if p == to_fbo { f.bias } else { [0.0; 4] });
        }
        glUseProgram(flat);
        let blue = [f.bias[0], f.bias[1], f.scale[2] + f.bias[2], f.scale[3] + f.bias[3]];
        uniform4(flat, "u_color", blue);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glViewport(0, 0, 128, 128);
        clear_color_buffer(if color_tex { &RGBA8 } else { f }, [1.0, 0.0, 0.0, 1.0]);
        glClear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        glBindTexture(GL_TEXTURE_2D, 2);
        draw_quad(to_fbo, [-1.0, -1.0, 0.0], [1.0, 1.0, 0.0]);
        glDisable(GL_DEPTH_TEST);
        /* the scissored stencil clear: the clear quad, colour mask 0 */
        glEnable(GL_SCISSOR_TEST);
        glScissor(32, 32, 64, 64);
        glClearStencil(1);
        glClear(GL_STENCIL_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
        if recreate & GL_COLOR_BUFFER_BIT != 0 {
            glDeleteRenderbuffers(1, &col);
            glBindRenderbuffer(GL_RENDERBUFFER, col);
            glRenderbufferStorage(GL_RENDERBUFFER, f.ifmt, 128, 128);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, col);
        } else {
            glDeleteRenderbuffers(1, &ds);
            glBindRenderbuffer(GL_RENDERBUFFER, ds);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 128, 128);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
        }
        glClearStencil(0);
        glClear(recreate & (GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT));
        if recreate & GL_COLOR_BUFFER_BIT != 0 {
            /* "Clearing of integer buffers is undefined so do clearing by rendering flat color." */
            draw_quad(flat, [-1.0, -1.0, 0.0], [1.0, 1.0, 0.0]);
        }
        glEnable(GL_DEPTH_TEST);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_EQUAL, 0, 0xff);
        glBindTexture(GL_TEXTURE_2D, 1);
        draw_quad(to_fbo, [-1.0, -1.0, 1.0], [1.0, 1.0, -1.0]);
        glDisable(GL_STENCIL_TEST);
        glDisable(GL_DEPTH_TEST);
        if color_tex {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glBindTexture(GL_TEXTURE_2D, col);
            glViewport(0, 0, 128, 128);
            draw_quad(from_fbo, [-1.0, -1.0, 0.0], [1.0, 1.0, 0.0]);
            let mut px = vec![0u8; 128 * 128 * 4];
            glReadPixels(0, 0, 128, 128, GL_RGBA, GL_UNSIGNED_BYTE, px.as_mut_ptr() as *mut c_void);
        } else {
            let mut px = vec![0u8; 128 * 128 * 16];
            let (format, ty) = match f.out {
                "ivec4" => (GL_RGBA_INTEGER, GL_INT),
                "uvec4" => (GL_RGBA_INTEGER, GL_UNSIGNED_INT),
                _ => (GL_RGBA, GL_UNSIGNED_BYTE),
            };
            glReadPixels(0, 0, 128, 128, format, ty, px.as_mut_ptr() as *mut c_void);
        }
        assert_eq!(err(), GL_NO_ERROR, "{:?}", with_platform(|p| p.log.clone()));
        glDeleteFramebuffers(1, &fbo);
        glDeleteRenderbuffers(1, &ds);
        if color_tex {
            glDeleteTextures(1, &col);
        } else {
            glDeleteRenderbuffers(1, &col);
        }
        glUseProgram(0);
        for p in [to_fbo, from_fbo, flat] {
            glDeleteProgram(p);
        }
        glFinish();
    }
}

/* ---- what a kick says about its render target ------------------------------ */

/// The kicks whose RT 0 is the format's (by the store of RT 0 in the tile list).
fn kicks_of(all: &[Kick], f: &Fmt) -> Vec<Kick> {
    all.iter()
        .filter(|k| {
            named(&decode(&k.tile), "Store Tile Buffer General")
                .iter()
                .any(|s| s.get("Buffer to Store") == 0 && s.get("Output Image Format") == u64::from(f.output))
        })
        .cloned()
        .collect()
}

/// The TLB writes of a fragment program: (TLBU writes, TLB writes) and the
/// words in the allocation that do not decode are skipped (past the end of
/// the program: the allocation's padding).
fn tlb_writes(code: &[u64]) -> (usize, usize) {
    const WADDR_TLB: u8 = 7;
    const WADDR_TLBU: u8 = 8;
    let (mut tlbu, mut tlb) = (0, 0);
    for &w in code {
        if let Ok(Instr::Alu(a)) = qpu_decode(w) {
            for (waddr, magic, writes) in [
                (a.add.waddr, a.add.magic, a.add.op != yakogl::shaderc::online::v3d::isa::AddOp::Nop),
                (a.mul.waddr, a.mul.magic, a.mul.op != yakogl::shaderc::online::v3d::isa::MulOp::Nop),
            ] {
                if magic && writes && waddr == WADDR_TLBU {
                    tlbu += 1;
                }
                if magic && writes && waddr == WADDR_TLB {
                    tlb += 1;
                }
            }
        }
    }
    (tlbu, tlb)
}

/// The constant of a uniform stream entry (`QUNIFORM_CONSTANT` is 0).
fn constants(u: &[V3dUniform]) -> Vec<u32> {
    u.iter().filter(|u| u.contents == 0).map(|u| u.data).collect()
}

/// Defect 1, the target: the R32I / R32UI kicks' render-target config, clear
/// packets and tile list.
fn check_rt_and_clear(f: &Fmt) {
    let _g = rig();
    recreate_case(f, false, GL_COLOR_BUFFER_BIT);
    let all = kicks();
    let ks = kicks_of(&all, f);
    assert!(!ks.is_empty(), "a kick stores RT 0 as {f:?}");
    for (n, k) in ks.iter().enumerate() {
        let rcl = decode(&k.rcl);
        let common = named(&rcl, "Tile Rendering Mode Cfg (Common)");
        assert_eq!(common.len(), 1);
        assert_eq!(common[0].get("Number of Render Targets"), 0, "one RT (count minus one)");
        assert_eq!(common[0].get("Maximum BPP of all render targets"), u64::from(V3D_INTERNAL_BPP_32));
        let color = named(&rcl, "Tile Rendering Mode Cfg (Color)");
        assert_eq!(color.len(), 1);
        /* v3dx_format_table.c R32I / R32UI rows (32I / 32UI, 32 bpp), clamp
         * INT for a pure integer format (v3dx_rcl.c:396-407) */
        assert_eq!(color[0].get("Render Target 0 Internal BPP"), u64::from(V3D_INTERNAL_BPP_32), "kick {n}");
        assert_eq!(color[0].get("Render Target 0 Internal Type"), u64::from(f.internal_type), "kick {n}");
        assert_eq!(color[0].get("Render Target 0 Clamp"), u64::from(V3D_RENDER_TARGET_CLAMP_INT), "kick {n}");
        /* a 32-bpp RT: PART1 only (v3dx_rcl.c:833-860) */
        let p1 = named(&rcl, "Tile Rendering Mode Cfg (Clear Colors Part1)");
        assert_eq!(p1.len(), 1, "kick {n}");
        assert!(named(&rcl, "Tile Rendering Mode Cfg (Clear Colors Part2)").is_empty(), "kick {n}");
        assert!(named(&rcl, "Tile Rendering Mode Cfg (Clear Colors Part3)").is_empty(), "kick {n}");
        assert_eq!(p1[0].get("Render Target number"), 0);
        assert_eq!(p1[0].get("Clear Color next 24 bits"), 0, "kick {n}: the case's green is 0");
        let tile = decode(&k.tile);
        for ld in named(&tile, "Load Tile Buffer General").into_iter().filter(|l| l.get("Buffer to Load") == 0) {
            assert_eq!(ld.get("Input Image Format"), u64::from(f.output), "kick {n}");
            assert_eq!(ld.get("Force alpha 1"), 0, "kick {n}: Mesa forces alpha only for an RGBX format");
        }
    }
    /* the first kick of the target cleared it to the case's red (1, 0, 0, 1):
     * the TLB's clear, red in the low word */
    let p1 = decode(&ks[0].rcl);
    assert_eq!(named(&p1, "Tile Rendering Mode Cfg (Clear Colors Part1)")[0].get("Clear Color low 32 bits"), 1);
}

/// Defect 1, the draws: every draw into the R32I / R32UI target writes the
/// TLB as Mesa's `vir_emit_tlb_color_write` does for an `f32_color_rb`
/// target with a vec4 output: one TLBU write with the 32-bit config, then
/// three TLB writes. The scissored stencil clear is one of them.
fn check_tlb_writes(f: &Fmt) {
    let _g = rig();
    recreate_case(f, false, GL_COLOR_BUFFER_BIT);
    let all = kicks();
    let ks = kicks_of(&all, f);
    let draws: Vec<&SeenDraw> = ks.iter().flat_map(|k| k.draws.iter()).collect();
    /* the case's draws: the textured quad, the stencil quad, the flat quad
     * and the second textured quad */
    assert_eq!(draws.len(), 4, "{draws:#?}");
    let stencil_quads = draws.iter().filter(|d| d.st.colormask == 0 && d.st.scissor && d.st.stencil_enabled).count();
    assert_eq!(stencil_quads, 1, "the scissored stencil clear is a quad with colour mask 0");
    let conf = tlb_config_32b(0, 4);
    for (n, d) in draws.iter().enumerate() {
        assert_eq!(tlb_writes(&d.fs_code), (1, 3), "draw {n} (colormask {:#x}): TLBU once, then TLB", d.st.colormask);
        assert!(
            constants(&d.fs_uniforms).contains(&conf),
            "draw {n} (colormask {:#x}): the TLBU config {conf:#x} (F32, vec4, RT 0, per pixel) in {:?}",
            d.st.colormask,
            d.fs_uniforms
        );
    }
}

#[test]
fn rbo_r32i_render_target_and_clear_packets_are_mesas() {
    check_rt_and_clear(&R32I);
}

#[test]
fn rbo_r32ui_render_target_and_clear_packets_are_mesas() {
    check_rt_and_clear(&R32UI);
}

#[test]
fn rbo_r32i_draws_write_the_tlb_32_bits_a_component() {
    check_tlb_writes(&R32I);
}

#[test]
fn rbo_r32ui_draws_write_the_tlb_32_bits_a_component() {
    check_tlb_writes(&R32UI);
}

/// An R32I target drawn, left for the window and drawn again: the second
/// kick loads it, in its own format and without forcing alpha.
#[test]
fn an_r32i_target_loaded_again_does_not_force_alpha() {
    let _g = rig();
    // SAFETY: plain GL calls.
    unsafe {
        let flat = link(FLAT_VS, &flat_fs("ivec4"));
        let (mut fbo, mut rb) = (0, 0);
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_R32I, 64, 64);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        glViewport(0, 0, 64, 64);
        glUseProgram(flat);
        uniform4(flat, "u_color", [3.0, 0.0, 0.0, 1.0]);
        draw_quad(flat, [-1.0, -1.0, 0.0], [0.0, 0.0, 0.0]);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFlush();
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        draw_quad(flat, [0.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
        assert_eq!(err(), GL_NO_ERROR);
        glFinish();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteRenderbuffers(1, &rb);
        glDeleteProgram(flat);
    }
    let ks = kicks_of(&kicks(), &R32I);
    let loads: Vec<Dec> = ks
        .iter()
        .flat_map(|k| decode(&k.tile))
        .filter(|d| d.name == "Load Tile Buffer General" && d.get("Buffer to Load") == 0)
        .collect();
    assert!(!loads.is_empty(), "the second kick loads RT 0");
    for ld in &loads {
        assert_eq!(ld.get("Input Image Format"), u64::from(V3D_OUTPUT_IMAGE_FORMAT_R32I));
        assert_eq!(ld.get("Force alpha 1"), 0);
    }
}

/* ---- defect 2: the next case's state, against a fresh context's ------------- */

/// A kick as text: every packet of its three lists with its fields, an
/// address field as the token of where its value first appeared in `addr`
/// (0 stays 0), then each draw's state, fragment program, uniforms and
/// sampler bindings (the record and sampler addresses as tokens too).
fn kick_text(k: &Kick, addr: &mut Vec<u64>) -> String {
    let mut tok = |v: u64| -> String {
        if v == 0 {
            return "0".into();
        }
        let i = addr.iter().position(|&a| a == v).unwrap_or_else(|| {
            addr.push(v);
            addr.len() - 1
        });
        format!("@{i}")
    };
    let mut s = String::new();
    for (list, bytes) in [("rcl", &k.rcl), ("tile", &k.tile), ("bcl", &k.bcl)] {
        for d in decode(bytes) {
            s += &format!("{list} {}:", d.name);
            for f in &pkt(d.name).fields {
                let v = d.field(f);
                let v = if f.address { tok(v) } else { format!("{v:#x}") };
                s += &format!(" {}={v}", f.name);
            }
            s += "\n";
        }
    }
    for d in &k.draws {
        s += &format!("draw st={:?} count={}\n", d.st, d.count);
        s += &format!("  fs={:016x?}\n  uniforms={:?}\n  storage={:08x?}\n", d.fs_code, d.fs_uniforms, d.fs_storage);
        for t in &d.tmu {
            s += &format!(
                "  tmu unit={} tex={} sampler={} {}x{}x{} layers={}\n",
                t.unit,
                tok(u64::from(t.tex_state)),
                tok(u64::from(t.sampler)),
                t.width,
                t.height,
                t.depth,
                t.array_size
            );
        }
    }
    s
}

/// The environment variable that makes `child_process` run a sequence, and
/// the file it writes the last case's kicks to.
const CHILD: &str = "YAKOGL_FBO_R32I_CHILD";
const CHILD_OUT: &str = "YAKOGL_FBO_R32I_CHILD_OUT";

/// In a child process (`CHILD` set): run the prefix case it names ("none",
/// "r32i", "r32ui"), then dEQP's
/// `recreate_depth_stencil.tex2d_rgba8_depth_stencil_rbo_depth24_stencil8`,
/// and write that case's kicks as text. A plain test run does nothing here.
#[test]
fn child_process() {
    let Ok(prefix) = std::env::var(CHILD) else { return };
    let out = std::env::var(CHILD_OUT).expect("the output file");
    let _g = rig();
    match prefix.as_str() {
        "none" => {}
        "r32i" => recreate_case(&R32I, false, GL_COLOR_BUFFER_BIT),
        "r32ui" => recreate_case(&R32UI, false, GL_COLOR_BUFFER_BIT),
        p => panic!("no prefix {p}"),
    }
    let _ = kicks();
    recreate_case(&RGBA8, true, GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
    let mut addr = Vec::new();
    let text: String = kicks().iter().map(|k| kick_text(k, &mut addr) + "--- kick\n").collect();
    std::fs::write(out, text).expect("the child's output");
}

/// Run `child_process` in a process of its own: a context that saw nothing
/// before `prefix`.
fn in_fresh_process(prefix: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_fbo_r32i_v3d");
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    let out = dir.join(format!("{prefix}-{}.txt", std::process::id()));
    let st = Command::new(std::env::current_exe().expect("this test binary"))
        .args(["--exact", "child_process", "--test-threads", "1", "--nocapture"])
        .env(CHILD, prefix)
        .env(CHILD_OUT, &out)
        .status()
        .expect("the child runs");
    assert!(st.success(), "the {prefix} child");
    let text = std::fs::read_to_string(&out).expect("the child's output");
    let _ = std::fs::remove_file(&out);
    text
}

/// Defect 2: after the R32I or the R32UI case, the RGBA8 + D24S8 case gets
/// exactly the lists, programs and uniforms a fresh context gives it.
#[test]
fn the_depth_stencil_case_after_rbo_r32i_gets_a_fresh_contexts_state() {
    let fresh = in_fresh_process("none");
    assert!(fresh.contains("Store Tile Buffer General"), "the case's kicks were recorded:\n{fresh}");
    for prefix in ["r32i", "r32ui"] {
        let after = in_fresh_process(prefix);
        if after != fresh {
            let first = fresh.lines().zip(after.lines()).position(|(a, b)| a != b);
            panic!(
                "after the {prefix} case the next case's state differs (line {first:?}):\nfresh:\n{fresh}\nafter:\n{after}"
            );
        }
    }
}
