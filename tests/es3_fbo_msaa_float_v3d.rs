// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo
//!
//! V3D 4.2 with `msaa-fbo`: the float colour formats of dEQP-GLES3
//! `fbo.msaa.{2,4}_samples.*` (plan #592, item fix-fbo-msaa-float, issue
//! #339 / RC8). HOST-ONLY: no GPU runs.
//!
//! What a 4x float renderbuffer goes through, from dEQP's order of calls
//! (`BasicFboMultisampleCase`, es3fFboMultisampleTests.cpp: storage, a
//! clear, a draw, a resolve blit into a single-sample framebuffer of the same
//! format, glReadPixels of it): the real GL core, the real V3D back end, the
//! REAL job builder (`driver/src/v3d/v3d_job.c` with the frame and texture
//! code, built with `cc` and loaded with `dlopen`, the rig of
//! tests/es3_fbo_r32i_v3d.rs), and a stand-in for the tile buffer that runs
//! each kick's render control list against the platform's memory. The
//! packets are decoded with Mesa's own `v3d_packet.xml`.
//!
//! The stand-in TLB (`tlb_run`) does what the RCL's packets say: every tile
//! starts from the clear colour of TILE_RENDERING_MODE_CFG_CLEAR_COLORS
//! (decoded by the RT's internal type), takes each LOAD_TILE_BUFFER_GENERAL
//! (ALL_SAMPLES from a UIF sample buffer, SAMPLE_0 from a raster image) and
//! writes each STORE_TILE_BUFFER_GENERAL (ALL_SAMPLES into the UIF sample
//! buffer, 4X as the average of each pixel's four samples, SAMPLE_0). It
//! shades nothing, so the draws of this file write no colour
//! (glColorMask all false): what the tile buffer holds is what was cleared
//! or loaded, which the stand-in has exactly. The UIF addressing is
//! `v3d_tex_load_box` / `v3d_tex_store_box` (driver/src/v3d/v3d_tex.c, Mesa's
//! `v3d_tiling.c`) over `v3d_tex_layout_msaa`; a sample s of pixel (x, y) is
//! texel (2x + s % 2, 2y + s / 2) of the 2w x 2h image, as Mesa lays out a
//! 4x surface (v3d_resource.c: twice the width and height).
//!
//! Mesa 26.2.1 (read only, `third_party/mesa-26.2.1/src`), what is pinned:
//!
//! - `v3dX(get_internal_type_bpp_for_output_format)`
//!   (gallium/drivers/v3d/v3dx_format_table.c:250-270): RGBA16F, RG16F and
//!   R16F are internal type 16F at 64 bpp (R16F and RG16F at 64 "to make
//!   sure the TLB doesn't throw away the alpha channel"); the clamp is NONE
//!   (neither sRGB nor integer: `clamp_for_format_and_type`, as
//!   driver/src/v3d/v3d_job.c `rt_internal` quotes it).
//! - The TLB resolves (averages) internal type 8 and 16F only
//!   (`v3d_format_supports_tlb_msaa_resolve`, the 4x check of
//!   `v3d_job_begin`), so the 16F formats are multisample-renderable with
//!   their resolve in the TLB, V3D_MAX_SAMPLES 4 (broadcom/common/
//!   v3d_limits.h): GL_SAMPLES lists 4.
//! - The multisampled surface is laid out and stored in its own format's
//!   block size (`rsc->cpp`) and `v3d_get_rt_format` of its format, with
//!   ALL_SAMPLES; the resolve is a store with DECIMATE 4X into the raster
//!   target (v3dx_rcl.c `store_general`).
//! - The clear of a 16F RT is the colour packed as R16G16B16A16_FLOAT, eight
//!   bytes (v3dx_draw.c `v3d_tlb_clear`), in CLEAR_COLORS PART1 and PART2;
//!   for a format with no alpha the GL core's alpha 1 (`tlb_clear`).
//! - TILE_BINNING_MODE_CFG and TILE_RENDERING_MODE_CFG_COMMON carry the 4x
//!   bit and the largest internal bpp (64).
//!
//! One difference from Mesa, the GL core's design and not the 4x path's:
//! RG16F (and RGB16F) renderbuffers are held in the RGBA16F surface (four
//! halves a pixel, `renderbuffer_surf_format`; tests/es3_color_buffer_float_v3d.rs),
//! so their RT is output format RGBA16F (cpp 8) where Mesa's is RG16F (cpp
//! 4). Internal type, bpp and clamp are Mesa's either way; the channels the
//! format lacks are read back as 0 and 1.
//!
//! The 32-bit float formats and R11F_G11F_B10F are colour-renderable only
//! with GL_EXT_color_buffer_float, which this build does not list: their
//! dEQP rows are NotSupported ("Format not supported") before any sample
//! count is asked, and the GL core refuses their storage. Pinned in
//! `float32_and_r11g11b10_are_not_renderbuffer_formats_here`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_fbo_msaa_float_v3d
//! ```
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
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::msaa_hw::v3d as hw;
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_fbo_msaa_float_v3d");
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
    trampoline!(v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, layout: *mut c_void) -> i32);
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

/* ---- the platform: memory that answers, kicks the stand-in TLB runs ------- */

struct Alloc {
    mem: Box<[u64]>,
    size: usize,
}

/// One kick as submitted: its render control list, the generic tile list
/// that list branches to, and its binning control list.
#[derive(Clone, Debug, Default)]
struct Kick {
    rcl: Vec<u8>,
    tile: Vec<u8>,
    bcl: Vec<u8>,
}

#[derive(Default)]
struct Platform {
    next: u64,
    allocs: BTreeMap<u64, Alloc>,
    kicks: Vec<Kick>,
    log: Vec<String>,
    /// What the stand-in TLB met and does not model (an internal type or
    /// image format of no row of its own).
    unmodelled: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

const HEAP_BASE: u64 = 0x0100_0000;

/// The bytes `gpu .. gpu + n` as a mutable slice, when one allocation holds
/// them all.
fn mem_at(p: &mut Platform, gpu: u64, n: usize) -> Option<&mut [u8]> {
    let (base, a) = p.allocs.range_mut(..=gpu).next_back()?;
    let lo = (gpu - base) as usize;
    // SAFETY: the allocation owns `size` bytes behind its u64 backing.
    let all = unsafe { core::slice::from_raw_parts_mut(a.mem.as_mut_ptr() as *mut u8, a.size) };
    all.get_mut(lo..lo.checked_add(n)?)
}

fn bytes_at(p: &mut Platform, gpu: u64, n: usize) -> Option<Vec<u8>> {
    mem_at(p, gpu, n).map(|s| s.to_vec())
}

unsafe extern "C" fn p_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    with_platform(|p| {
        if size == 0 || size > 256 << 20 {
            return -12;
        }
        let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
        let gpu = HEAP_BASE + p.next;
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

/// A kick: keep its lists, then run the render control list on the stand-in
/// TLB, so the job's stores are in memory before the GL core reads it.
unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
    if len != size_of::<V3dKick>() {
        return -22;
    }
    // SAFETY: the back end passes a live V3dKick of that size.
    let k = unsafe { *(kick as *const V3dKick) };
    with_platform(|p| {
        let mut list =
            |lo: u32, hi: u32| bytes_at(p, u64::from(lo), hi.saturating_sub(lo) as usize).unwrap_or_default();
        let rcl = list(k.rcl_start, k.rcl_end);
        let bcl = list(k.bcl_start, k.bcl_end);
        let tile = decode(&rcl)
            .iter()
            .find(|d| d.name == "Start Address of Generic Tile List")
            .map(|d| list(d.get("start") as u32, d.get("end") as u32))
            .unwrap_or_default();
        let kick = Kick { rcl, tile, bcl };
        tlb_run(p, &kick);
        p.kicks.push(kick);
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

/* ---- Mesa's packet definitions, read from v3d_packet.xml ------------------ */

const XML: &str = "third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml";

struct Field {
    name: String,
    start: u32,
    size: u32,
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
                    p.fields.push(Field { name, start, size });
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
    /// Field `field` of this packet, bit `start` counted from the byte after the opcode.
    fn get(&self, field: &str) -> u64 {
        let p = pkt(self.name);
        let f = p
            .fields
            .iter()
            .find(|f| f.name == field)
            .unwrap_or_else(|| panic!("{XML}: \"{}\" has no field \"{field}\"", self.name));
        let mut v: u128 = 0;
        for (i, b) in self.data.iter().enumerate().take(16) {
            v |= (*b as u128) << (8 * i);
        }
        ((v >> f.start) & ((1u128 << f.size) - 1)) as u64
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

const CLEAR1: &str = "Tile Rendering Mode Cfg (Clear Colors Part1)";
const CLEAR2: &str = "Tile Rendering Mode Cfg (Clear Colors Part2)";
const CLEAR3: &str = "Tile Rendering Mode Cfg (Clear Colors Part3)";
const COLOR: &str = "Tile Rendering Mode Cfg (Color)";
const COMMON: &str = "Tile Rendering Mode Cfg (Common)";
const BINNING: &str = "Tile Binning Mode Cfg";
const LOAD: &str = "Load Tile Buffer General";
const STORE: &str = "Store Tile Buffer General";

/// `Decimate Mode` (v3d_packet.xml:117-121).
const DECIMATE_SAMPLE_0: u64 = 0;
const DECIMATE_4X: u64 = 1;
const DECIMATE_ALL_SAMPLES: u64 = 3;

/* ---- half floats ----------------------------------------------------------- */

/// An f32 as an IEEE half, rounded to nearest even (normal halves, zero).
fn to_f16(x: f32) -> u16 {
    let b = x.to_bits();
    let s = ((b >> 16) & 0x8000) as u16;
    let e = ((b >> 23) & 0xff) as i32;
    let m = b & 0x7f_ffff;
    if e == 0 && m == 0 {
        return s;
    }
    let e16 = e - 127 + 15;
    assert!(e16 > 0 && e16 < 31, "{x}: a normal half");
    let mut v = ((e16 as u32) << 10) | (m >> 13);
    let rem = m & 0x1fff;
    if rem > 0x1000 || (rem == 0x1000 && v & 1 == 1) {
        v += 1;
    }
    s | v as u16
}

fn from_f16(h: u16) -> f32 {
    let s = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let e = i32::from((h >> 10) & 0x1f);
    let m = f32::from(h & 0x3ff);
    s * match e {
        0 => m * (2.0f32).powi(-24),
        31 if m == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + m / 1024.0) * (2.0f32).powi(e - 15),
    }
}

/* ---- the stand-in tile buffer ------------------------------------------------ */

/// A pixel of the tile buffer, as floats (16F halves widened, 8-bit unorm
/// divided by 255).
type Px = [f32; 4];

/// Bytes a pixel of output image format `f` takes in memory, and its
/// channel count, for the rows the stand-in models.
fn image_format(f: u32) -> Option<(usize, usize)> {
    match f {
        hw::fmt::RGBA8 => Some((4, 4)),
        hw::fmt::RGBA16F => Some((8, 4)),
        hw::fmt::RG16F => Some((4, 2)),
        hw::fmt::R16F => Some((2, 1)),
        _ => None,
    }
}

fn unpack(f: u32, b: &[u8]) -> Px {
    let mut px = [0.0, 0.0, 0.0, 1.0];
    match f {
        hw::fmt::RGBA8 => {
            for c in 0..4 {
                px[c] = f32::from(b[c]) / 255.0;
            }
        }
        _ => {
            let (_, n) = image_format(f).expect("a modelled format");
            for (c, v) in px.iter_mut().enumerate().take(n) {
                *v = from_f16(u16::from_le_bytes([b[2 * c], b[2 * c + 1]]));
            }
        }
    }
    px
}

fn pack(f: u32, px: Px, out: &mut [u8]) {
    match f {
        hw::fmt::RGBA8 => {
            for c in 0..4 {
                out[c] = (px[c].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
        _ => {
            let (_, n) = image_format(f).expect("a modelled format");
            for c in 0..n {
                out[2 * c..2 * c + 2].copy_from_slice(&to_f16(px[c]).to_le_bytes());
            }
        }
    }
}

/// The 128 clear bits of RT `n` from the three CLEAR_COLORS parts
/// (v3d_packet.xml:1103-1149: 32 + 24 + 32 + 24 + 16).
fn clear_bits(rcl: &[Dec], n: u64) -> u128 {
    let rt = |name: &str| rcl.iter().find(|d| d.name == name && d.get("Render Target number") == n).cloned();
    let mut v: u128 = 0;
    if let Some(d) = rt(CLEAR1) {
        v |= u128::from(d.get("Clear Color low 32 bits")) | u128::from(d.get("Clear Color next 24 bits")) << 32;
    }
    if let Some(d) = rt(CLEAR2) {
        v |= u128::from(d.get("Clear Color mid-low 32 bits")) << 56
            | u128::from(d.get("Clear Color mid-high 24 bits")) << 88;
    }
    if let Some(d) = rt(CLEAR3) {
        v |= u128::from(d.get("Clear Color high 16 bits")) << 112;
    }
    v
}

/// The clear colour of an RT of internal type `ty`, as the tile buffer holds
/// it: four halves for 16F, four bytes for 8.
fn clear_px(ty: u64, bits: u128) -> Option<Px> {
    match ty as u32 {
        hw::INTERNAL_TYPE_16F => Some(core::array::from_fn(|c| from_f16((bits >> (16 * c)) as u16))),
        hw::INTERNAL_TYPE_8 => Some(core::array::from_fn(|c| ((bits >> (8 * c)) & 0xff) as f32 / 255.0)),
        _ => None,
    }
}

/// The UIF layout `v3d_tex_layout_msaa` gives a w x h RT's samples at `cpp`.
fn ms_tex_layout(w: u32, h: u32, cpp: u32) -> V3dTexLayout {
    let mut l = V3dTexLayout::default();
    let f: unsafe extern "C" fn(u32, u32, u32, *mut V3dTexLayout) -> bool =
        // SAFETY: the C function's signature (src/v3d/ffi.rs).
        unsafe { std::mem::transmute(sym("v3d_tex_layout_msaa")) };
    // SAFETY: an out-parameter of the C call.
    assert!(unsafe { f(w, h, cpp, &mut l) }, "{w}x{h} cpp {cpp}");
    l
}

/// The 2w x 2h sample image of a w x h RT in `fmt`, read from the UIF
/// buffer at `address` through the C layout code.
fn ms_read(p: &mut Platform, address: u64, w: u32, h: u32, fmt: u32) -> Option<Vec<u8>> {
    let (cpp, _) = image_format(fmt)?;
    let l = ms_tex_layout(w, h, cpp as u32);
    let image = mem_at(p, address, l.size as usize)?;
    let stride = 2 * w * cpp as u32;
    let mut out = vec![0u8; (stride * 2 * h) as usize];
    let f: unsafe extern "C" fn(*const u8, *const V3dTexLayout, u32, u32, u32, u32, u32, *mut u8, u32) -> bool =
        // SAFETY: the C function's signature (src/v3d/ffi.rs).
        unsafe { std::mem::transmute(sym("v3d_tex_load_box")) };
    // SAFETY: `image` holds the layout's size, `out` the box.
    assert!(unsafe { f(image.as_ptr(), &l, 0, 0, 0, 2 * w, 2 * h, out.as_mut_ptr(), stride) });
    Some(out)
}

fn ms_write(p: &mut Platform, address: u64, w: u32, h: u32, fmt: u32, src: &[u8]) -> Option<()> {
    let (cpp, _) = image_format(fmt)?;
    let l = ms_tex_layout(w, h, cpp as u32);
    let image = mem_at(p, address, l.size as usize)?;
    let stride = 2 * w * cpp as u32;
    let f: unsafe extern "C" fn(*mut u8, *const V3dTexLayout, u32, u32, u32, u32, u32, *const u8, u32) -> bool =
        // SAFETY: the C function's signature (src/v3d/ffi.rs).
        unsafe { std::mem::transmute(sym("v3d_tex_store_box")) };
    // SAFETY: `image` holds the layout's size, `src` the box.
    assert!(unsafe { f(image.as_mut_ptr(), &l, 0, 0, 0, 2 * w, 2 * h, src.as_ptr(), stride) });
    Some(())
}

/// Texel (x, y) of the 2w x 2h sample image that holds sample `s` of pixel
/// (px, py).
fn sample_texel(px: u32, py: u32, s: u32) -> (u32, u32) {
    (2 * px + s % 2, 2 * py + s / 2)
}

/// Run one kick's render control list on the stand-in tile buffer (see the
/// file's header). The whole frame is one tile buffer here: every tile of
/// a kick runs the same generic tile list.
fn tlb_run(p: &mut Platform, k: &Kick) {
    let rcl = decode(&k.rcl);
    let tile = decode(&k.tile);
    let Some(common) = rcl.iter().find(|d| d.name == COMMON) else { return };
    let (w, h) = (common.get("Image Width (pixels)") as u32, common.get("Image Height (pixels)") as u32);
    let samples = if common.get("Multisample Mode (4x)") != 0 { 4 } else { 1 };
    let rts = common.get("Number of Render Targets") + 1;
    let Some(color) = rcl.iter().find(|d| d.name == COLOR) else { return };
    let npx = (w * h) as usize;
    /* every tile starts from the clear values (the first dummy tile's
     * CLEAR_TILE_BUFFERS, then each tile's own after its stores) */
    let mut tlb: Vec<Vec<Px>> = Vec::new();
    for n in 0..rts {
        let ty = color.get(&format!("Render Target {n} Internal Type"));
        let px = clear_px(ty, clear_bits(&rcl, n)).unwrap_or_else(|| {
            p.unmodelled.push(format!("internal type {ty}"));
            [0.0; 4]
        });
        tlb.push(vec![px; npx * samples]);
    }
    let at = |x: u32, y: u32, s: usize| (y * w + x) as usize * samples + s;
    for d in &tile {
        let is_load = d.name == LOAD;
        if !is_load && d.name != STORE {
            continue;
        }
        let buf = d.get(if is_load { "Buffer to Load" } else { "Buffer to Store" });
        if buf as usize >= tlb.len() {
            /* Z, stencil, none: no colour */
            continue;
        }
        let fmt = d.get(if is_load { "Input Image Format" } else { "Output Image Format" }) as u32;
        let Some((cpp, _)) = image_format(fmt) else {
            p.unmodelled.push(format!("image format {fmt}"));
            continue;
        };
        let address = d.get("Address");
        let decimate = d.get("Decimate mode");
        let mf = d.get("Memory Format") as u32;
        let rt = &mut tlb[buf as usize];
        match (is_load, decimate) {
            (_, DECIMATE_ALL_SAMPLES) => {
                assert_eq!(samples, 4, "ALL_SAMPLES of a 1x job");
                assert_eq!(mf, hw::MEMORY_FORMAT_UIF_NO_XOR, "a sample buffer is UIF: {d:?}");
                let stride = (2 * w) as usize * cpp;
                if is_load {
                    let Some(img) = ms_read(p, address, w, h, fmt) else {
                        p.unmodelled.push(format!("load of {address:#x}: no memory"));
                        continue;
                    };
                    for y in 0..h {
                        for x in 0..w {
                            for s in 0..4 {
                                let (tx, ty) = sample_texel(x, y, s);
                                let o = ty as usize * stride + tx as usize * cpp;
                                rt[at(x, y, s as usize)] = unpack(fmt, &img[o..o + cpp]);
                            }
                        }
                    }
                } else {
                    let mut img = vec![0u8; stride * 2 * h as usize];
                    for y in 0..h {
                        for x in 0..w {
                            for s in 0..4 {
                                let (tx, ty) = sample_texel(x, y, s);
                                let o = ty as usize * stride + tx as usize * cpp;
                                pack(fmt, rt[at(x, y, s as usize)], &mut img[o..o + cpp]);
                            }
                        }
                    }
                    if ms_write(p, address, w, h, fmt, &img).is_none() {
                        p.unmodelled.push(format!("store to {address:#x}: no memory"));
                    }
                }
            }
            (_, DECIMATE_4X | DECIMATE_SAMPLE_0) => {
                assert_eq!(mf, hw::MEMORY_FORMAT_RASTER, "a raster image: {d:?}");
                let stride = d.get("Height in UB or Stride") as usize;
                let Some(img) = mem_at(p, address, stride * h as usize) else {
                    p.unmodelled.push(format!("raster {address:#x}: no memory"));
                    continue;
                };
                for y in 0..h {
                    for x in 0..w {
                        let o = y as usize * stride + x as usize * cpp;
                        if is_load {
                            let v = unpack(fmt, &img[o..o + cpp]);
                            for s in 0..samples {
                                rt[at(x, y, s)] = v;
                            }
                        } else if decimate == DECIMATE_4X {
                            assert_eq!(samples, 4, "a 4X resolve of a 1x job");
                            let mut v = [0.0f32; 4];
                            for s in 0..4 {
                                for c in 0..4 {
                                    v[c] += rt[at(x, y, s)][c] / 4.0;
                                }
                            }
                            pack(fmt, v, &mut img[o..o + cpp]);
                        } else {
                            pack(fmt, rt[at(x, y, 0)], &mut img[o..o + cpp]);
                        }
                    }
                }
            }
            _ => p.unmodelled.push(format!("decimate {decimate}")),
        }
    }
}

/* ---- the context ------------------------------------------------------------ */

static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The one context and back end of the file; the tests take turns and each
/// starts with nothing recorded and nothing pending.
fn rig() -> MutexGuard<'static, ()> {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    ONCE.call_once(|| {
        // SAFETY: statics; the lock serialises every GL call of the file.
        unsafe {
            osal_set_ops(osal());
            yakogl::backend::g_backend = &yakogl_backend_v3d;
            assert_eq!(yakogl::backend::init(), 0, "{:?}", with_platform(|p| p.log.clone()));
            assert!(!context::gl_context_create(64, 64).is_null(), "{:?}", with_platform(|p| p.log.clone()));
        }
    });
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glFinish();
        while glGetError() != GL_NO_ERROR {}
    }
    with_platform(|p| {
        p.kicks.clear();
        p.log.clear();
        p.unmodelled.clear();
    });
    g
}

/// The kicks since the last call, after a glFinish; the stand-in TLB met
/// nothing it does not model.
fn kicks() -> Vec<Kick> {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    let (k, un, log) =
        with_platform(|p| (core::mem::take(&mut p.kicks), core::mem::take(&mut p.unmodelled), p.log.clone()));
    assert!(un.is_empty(), "the stand-in TLB does not model {un:?}; {log:?}");
    k
}

fn err() -> GLenum {
    // SAFETY: plain GL calls.
    unsafe {
        let e = glGetError();
        while glGetError() != GL_NO_ERROR {}
        e
    }
}

fn geti(pname: GLenum) -> GLint {
    let mut v = -1;
    // SAFETY: one value.
    unsafe { glGetIntegerv(pname, &mut v) };
    v
}

/// glGetInternalformativ(GL_RENDERBUFFER, format, GL_NUM_SAMPLE_COUNTS) and
/// the GL_SAMPLES list, and the error of each call.
fn sample_counts(format: GLenum) -> (GLenum, Vec<GLint>) {
    let mut n = -1;
    // SAFETY: room for one value.
    unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, GL_NUM_SAMPLE_COUNTS, 1, &mut n) };
    let e = err();
    if e != GL_NO_ERROR {
        return (e, Vec::new());
    }
    let mut v = vec![-1; n.max(0) as usize];
    if n > 0 {
        // SAFETY: room for `n` values.
        unsafe { glGetInternalformativ(GL_RENDERBUFFER, format, GL_SAMPLES, n, v.as_mut_ptr()) };
    }
    (err(), v)
}

/* ---- framebuffers, the program, the draw ----------------------------------- */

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

/// A bound w x h framebuffer of one `format` renderbuffer of `samples` on
/// COLOR_ATTACHMENT0, or the storage error.
fn framebuffer(samples: GLsizei, format: GLenum, w: GLsizei, h: GLsizei) -> Result<Fbo, GLenum> {
    let (mut fb, mut rb) = (0, 0);
    // SAFETY: plain GL calls; room for one name each.
    unsafe {
        glGenFramebuffers(1, &mut fb);
        glBindFramebuffer(GL_FRAMEBUFFER, fb);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        while glGetError() != GL_NO_ERROR {}
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, format, w, h);
    }
    let fbo = Fbo { fb, rb };
    let e = err();
    if e != GL_NO_ERROR {
        return Err(e);
    }
    // SAFETY: a renderbuffer this test made.
    unsafe {
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
        glViewport(0, 0, w, h);
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{format:#x} x{samples}");
    }
    assert_eq!(err(), GL_NO_ERROR);
    Ok(fbo)
}

fn rb_samples(rb: GLuint) -> GLint {
    let mut v = -1;
    // SAFETY: one value; a renderbuffer this test made.
    unsafe {
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut v);
    }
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
        assert_eq!(ok, 1, "{text} did not compile");
        s
    }
}

/// dEQP's `FlatColorShader` (es3fFboTestUtil.cpp) for a float target.
fn flat_program() -> GLuint {
    static P: OnceLock<GLuint> = OnceLock::new();
    *P.get_or_init(|| {
        let v = shader(
            GL_VERTEX_SHADER,
            "#version 300 es\nin highp vec4 a_position;\nvoid main (void)\n{\n    gl_Position = a_position;\n}\n",
        );
        let f = shader(
            GL_FRAGMENT_SHADER,
            "#version 300 es\nuniform highp vec4 u_color;\nlayout(location = 0) out highp vec4 o_color;\n\
             void main (void)\n{\n    o_color = u_color;\n}\n",
        );
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, v);
            glAttachShader(p, f);
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1);
            p
        }
    })
}

/// A whole-target quad with every colour channel masked: a real 4x draw
/// that writes no colour, so the job loads the kept samples and stores them
/// again, which the stand-in TLB runs exactly.
fn masked_draw() {
    let pos = [-1.0f32, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0];
    let idx = [0u16, 1, 2, 2, 1, 3];
    let p = flat_program();
    // SAFETY: the arrays outlive the draw, which reads them before returning.
    unsafe {
        glUseProgram(p);
        glUniform4f(glGetUniformLocation(p, c"u_color".as_ptr()), 0.5, 0.5, 0.5, 1.0);
        glColorMask(0, 0, 0, 0);
        let pl = glGetAttribLocation(p, c"a_position".as_ptr()) as GLuint;
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glEnableVertexAttribArray(pl);
        glVertexAttribPointer(pl, 4, GL_FLOAT, 0, 0, pos.as_ptr() as *const c_void);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, idx.as_ptr() as *const c_void);
        glDisableVertexAttribArray(pl);
        glColorMask(1, 1, 1, 1);
        glUseProgram(0);
        glFinish();
    }
    assert_eq!(err(), GL_NO_ERROR);
}

/// glReadPixels(GL_RGBA, GL_FLOAT) of the bound read framebuffer.
fn read_rgba_f32(w: i32, h: i32) -> (GLenum, Vec<Px>) {
    let mut out = vec![[f32::NAN; 4]; (w * h) as usize];
    // SAFETY: room for w * h RGBA floats.
    unsafe {
        while glGetError() != GL_NO_ERROR {}
        glReadPixels(0, 0, w, h, GL_RGBA, GL_FLOAT, out.as_mut_ptr() as *mut c_void);
    }
    (err(), out)
}

/* ---- the formats --------------------------------------------------------- */

/// One float colour format of dEQP's fbo.msaa list (and RGB16F, the fourth
/// name of GL_EXT_color_buffer_half_float).
#[derive(Clone, Copy, Debug)]
struct Fmt {
    gl: GLenum,
    /// The output image format of its RT here.
    output: u32,
    /// Mesa's output image format (v3dx_format_table.c:90-100).
    mesa_output: u32,
    /// Channels the format has (the rest read back as 0, 0, 1).
    channels: usize,
}

const R16F: Fmt = Fmt { gl: GL_R16F, output: hw::fmt::R16F, mesa_output: hw::fmt::R16F, channels: 1 };
/* held in the RGBA16F surface (the header's one difference) */
const RG16F: Fmt = Fmt { gl: GL_RG16F, output: hw::fmt::RGBA16F, mesa_output: hw::fmt::RG16F, channels: 2 };
const RGBA16F: Fmt = Fmt { gl: GL_RGBA16F, output: hw::fmt::RGBA16F, mesa_output: hw::fmt::RGBA16F, channels: 4 };
const RGB16F: Fmt = Fmt { gl: GL_RGB16F, output: hw::fmt::RGBA16F, mesa_output: hw::fmt::RGBA16F, channels: 3 };

const DEQP_16F: [Fmt; 3] = [R16F, RG16F, RGBA16F];

/// What glReadPixels(RGBA, FLOAT) returns for a pixel holding `v`: the
/// format's channels, then 0 and alpha 1.
fn as_read(f: &Fmt, v: Px) -> Px {
    core::array::from_fn(|c| {
        if c < f.channels {
            v[c]
        } else if c == 3 {
            1.0
        } else {
            0.0
        }
    })
}

/// The colour a clear of `f` puts in the tile buffer: the application's,
/// but alpha 1 for a format with no alpha (R16F, RG16F, RGB16F). That is the
/// GL core's rule for every format without alpha bits (src/gl/draw.rs
/// `apply_clear_plan`: GL reads such a buffer's alpha as 1), not the 4x
/// path's; Mesa packs the colour as given. No store and no read shows the
/// difference: an R16F store writes red alone, and RG16F / RGB16F, held in
/// the RGBA16F surface, read their alpha back as 1.
fn tlb_clear(f: &Fmt, c: Px) -> Px {
    [c[0], c[1], c[2], if f.channels < 4 { 1.0 } else { c[3] }]
}

/* ---- the job words ---------------------------------------------------------- */

/// The 4x job of one w x h RT of `f`, checked against Mesa: the binning and
/// rendering configs, the RT's tile buffer row, the clear words of `clear`
/// (None: the RT is loaded), its loads and its stores. Returns the sample
/// buffer's address.
fn check_4x_job(k: &Kick, f: &Fmt, w: u32, h: u32, clear: Option<Px>) -> u64 {
    let what = format!("{:#x} {w}x{h}", f.gl);
    let bcl = decode(&k.bcl);
    let bin = named(&bcl, BINNING);
    assert_eq!(bin.len(), 1, "{what}: one binning config");
    assert_eq!(bin[0].get("Multisample Mode (4x)"), 1, "{what}: binned at 4x");
    assert_eq!(bin[0].get("Maximum BPP of all render targets"), u64::from(hw::INTERNAL_BPP_64), "{what}");
    assert_eq!(bin[0].get("Number of Render Targets"), 0, "{what}: one RT (minus one)");

    let rcl = decode(&k.rcl);
    let common = named(&rcl, COMMON);
    assert_eq!(common.len(), 1, "{what}");
    let c = common[0];
    assert_eq!((c.get("Image Width (pixels)"), c.get("Image Height (pixels)")), (u64::from(w), u64::from(h)));
    assert_eq!(c.get("Multisample Mode (4x)"), 1, "{what}: rendered at 4x");
    assert_eq!(c.get("Maximum BPP of all render targets"), u64::from(hw::INTERNAL_BPP_64), "{what}");

    /* v3dx_format_table.c:250-270 for Mesa's own output format, and the
     * same row for the one the RT is drawn in here */
    for out in [f.output, f.mesa_output] {
        let row = if out == hw::fmt::RG16F {
            /* Mesa's RG16F row (v3dx_format_table.c:263-269); not one
             * rt_internal has, the GL core never draws RG16F */
            hw::RtInternal { ty: hw::INTERNAL_TYPE_16F, bpp: hw::INTERNAL_BPP_64, clamp: hw::CLAMP_NONE }
        } else {
            hw::rt_internal(out).expect("a row")
        };
        assert_eq!(row, hw::RtInternal { ty: hw::INTERNAL_TYPE_16F, bpp: hw::INTERNAL_BPP_64, clamp: hw::CLAMP_NONE });
    }
    let color = named(&rcl, COLOR);
    assert_eq!(color.len(), 1, "{what}");
    assert_eq!(
        (
            color[0].get("Render Target 0 Internal Type"),
            color[0].get("Render Target 0 Internal BPP"),
            color[0].get("Render Target 0 Clamp")
        ),
        (u64::from(hw::INTERNAL_TYPE_16F), u64::from(hw::INTERNAL_BPP_64), u64::from(hw::CLAMP_NONE)),
        "{what}: 16F at 64 bpp, no clamp"
    );
    /* v3d_tlb_clear: the colour packed as R16G16B16A16_FLOAT, 8 bytes:
     * PART1 and PART2, no PART3 (a 64-bpp RT) */
    assert_eq!(named(&rcl, CLEAR1).len(), 1, "{what}");
    assert_eq!(named(&rcl, CLEAR2).len(), 1, "{what}");
    assert!(named(&rcl, CLEAR3).is_empty(), "{what}");
    let bits = clear_bits(&rcl, 0);
    let want = match clear {
        Some(px) => tlb_clear(f, px).iter().enumerate().fold(0u128, |v, (i, x)| v | u128::from(to_f16(*x)) << (16 * i)),
        None => 0,
    };
    assert_eq!(bits, want, "{what}: the clear words of {clear:?}");

    let tile = decode(&k.tile);
    let loads = named(&tile, LOAD);
    let stores = named(&tile, STORE);
    let cpp = hw::output_cpp(f.output).expect("a cpp");
    let ms = hw::ms_layout(w, h, cpp).expect("a layout");
    let tex = ms_tex_layout(w, h, cpp);
    assert_eq!((tex.slices[0].tiling, tex.size), (ms.memory_format, ms.size), "{what}: the model is v3d_tex.c's");
    let fields = |d: &Dec, fmt: &str, buf: &str| {
        (
            d.get(buf),
            d.get("Memory Format") as u32,
            d.get(fmt) as u32,
            d.get("Height in UB or Stride") as u32,
            d.get("Decimate mode"),
        )
    };
    assert_eq!(stores.len(), 2, "{what}: the samples, then the resolve: {stores:?}");
    let s0 = stores[0];
    assert_eq!(
        fields(s0, "Output Image Format", "Buffer to Store"),
        (0, hw::MEMORY_FORMAT_UIF_NO_XOR, f.output, ms.height_in_ub, DECIMATE_ALL_SAMPLES),
        "{what}: the samples kept, UIF at the format's cpp ({cpp})"
    );
    let ms_address = s0.get("Address");
    assert!(ms_address != 0 && ms_address.is_multiple_of(4096), "{what}: {ms_address:#x}");
    let s1 = stores[1];
    let (b, mf, of, _, dec) = fields(s1, "Output Image Format", "Buffer to Store");
    assert_eq!((b, mf, of, dec), (0, hw::MEMORY_FORMAT_RASTER, f.output, DECIMATE_4X), "{what}: the TLB resolve");
    assert_eq!(s1.get("R/B swap"), 0, "{what}");
    match clear {
        Some(_) => assert!(loads.is_empty(), "{what}: cleared, nothing loaded: {loads:?}"),
        None => {
            assert_eq!(loads.len(), 1, "{what}: the kept samples loaded: {loads:?}");
            assert_eq!(
                fields(loads[0], "Input Image Format", "Buffer to Load"),
                (0, hw::MEMORY_FORMAT_UIF_NO_XOR, f.output, ms.height_in_ub, DECIMATE_ALL_SAMPLES),
                "{what}"
            );
            assert_eq!(loads[0].get("Address"), ms_address, "{what}: from the buffer the last job stored");
            assert_eq!(loads[0].get("Force alpha 1"), 0, "{what}");
        }
    }
    ms_address
}

/// Write sample `s` of every pixel of the w x h sample buffer at `address`
/// in output format `fmt`, as a draw with partial coverage would have left
/// it.
fn poke_samples(address: u64, w: u32, h: u32, fmt: u32, v: impl Fn(u32, u32, u32) -> Px) {
    with_platform(|p| {
        let (cpp, _) = image_format(fmt).expect("a modelled format");
        let stride = (2 * w) as usize * cpp;
        let mut img = vec![0u8; stride * 2 * h as usize];
        for y in 0..h {
            for x in 0..w {
                for s in 0..4 {
                    let (tx, ty) = sample_texel(x, y, s);
                    let o = ty as usize * stride + tx as usize * cpp;
                    pack(fmt, v(x, y, s), &mut img[o..o + cpp]);
                }
            }
        }
        ms_write(p, address, w, h, fmt, &img).expect("the sample buffer is memory");
    });
}

/// Four samples per pixel whose average is exact in a half: an edge across
/// the pixel, values past [0, 1] and below 0 (no clamp on a 16F RT).
fn edge_samples(x: u32, y: u32, s: u32) -> Px {
    let base = (x + 2 * y) as f32 * 0.125;
    match s {
        0 => [base, 2.0, -1.0, 0.25],
        1 => [base + 0.5, 1.0, -0.5, 0.75],
        2 => [base + 1.0, 0.0, 0.5, 1.0],
        _ => [base + 1.5, 3.0, 3.0, 2.0],
    }
}

fn edge_resolved(x: u32, y: u32) -> Px {
    let mut v = [0.0f32; 4];
    for s in 0..4 {
        for (c, x) in edge_samples(x, y, s).iter().enumerate() {
            v[c] += x / 4.0;
        }
    }
    v
}

/// dEQP's sequence for one format at w x h: 4x storage, a clear (one 4x job,
/// its samples and its TLB resolve), the samples an edge leaves, a draw
/// that loads them, the resolve blit into a 1x framebuffer of the same
/// format, and glReadPixels of that.
fn run_4x(f: &Fmt, w: u32, h: u32) {
    let _g = rig();
    let what = format!("{:#x} {w}x{h}", f.gl);
    let (wi, hi) = (w as GLsizei, h as GLsizei);
    let ms = framebuffer(4, f.gl, wi, hi).unwrap_or_else(|e| panic!("{what}: 4x storage: {e:#x}"));
    assert_eq!(rb_samples(ms.rb), 4, "{what}");
    assert_eq!((geti(GL_SAMPLE_BUFFERS), geti(GL_SAMPLES)), (1, 4), "{what}");

    /* the clear: values past [0, 1] and below 0 reach the 16F tile buffer
     * unclamped (ES 3.0.6 4.2.3 clamps only a fixed-point buffer's) */
    let clear = [1.5, -0.25, 0.75, 2.0];
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(clear[0], clear[1], clear[2], clear[3]);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR);
    let k = kicks();
    assert_eq!(k.len(), 1, "{what}: one job for the clear");
    let ms_address = check_4x_job(&k[0], f, w, h, Some(clear));

    /* the resolve of the clear, read through the 1x framebuffer */
    let resolved = |what: &str, want: &dyn Fn(u32, u32) -> Px| {
        let dst = framebuffer(0, f.gl, wi, hi).expect("a single-sample target of the same format");
        // SAFETY: plain GL calls on names this test made.
        unsafe {
            glBindFramebuffer(GL_READ_FRAMEBUFFER, ms.fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fb);
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            glBlitFramebuffer(0, 0, wi, hi, 0, 0, wi, hi, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        }
        assert_eq!(err(), GL_NO_ERROR, "{what}: the resolve blit");
        // SAFETY: a framebuffer this test made.
        unsafe { glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fb) };
        let (e, px) = read_rgba_f32(wi, hi);
        assert_eq!(e, GL_NO_ERROR, "{what}: glReadPixels RGBA/FLOAT");
        for y in 0..h {
            for x in 0..w {
                let got = px[(y * w + x) as usize];
                assert_eq!(got, as_read(f, want(x, y)), "{what}: pixel ({x}, {y})");
            }
        }
        drop(dst);
        // SAFETY: the framebuffer this test made.
        unsafe { glBindFramebuffer(GL_FRAMEBUFFER, ms.fb) };
    };
    resolved(&format!("{what} after the clear"), &|_, _| clear);

    /* the multisample buffer itself is no read source (ES 3.0.6 4.3.1) */
    let (e, _) = read_rgba_f32(wi, hi);
    assert_eq!(e, GL_INVALID_OPERATION, "{what}: glReadPixels of the 4x framebuffer");

    /* the samples an edge leaves; the next job loads them, keeps them and
     * resolves their average */
    poke_samples(ms_address, w, h, f.output, edge_samples);
    masked_draw();
    let k = kicks();
    assert_eq!(k.len(), 1, "{what}: one job for the draw");
    assert_eq!(check_4x_job(&k[0], f, w, h, None), ms_address, "{what}: the same sample buffer");
    resolved(&format!("{what} after the draw"), &edge_resolved);

    /* the samples the draw's job stored are the ones it loaded */
    let img = with_platform(|p| ms_read(p, ms_address, w, h, f.output)).expect("the samples");
    let (cpp, _) = image_format(f.output).unwrap();
    for (x, y, s) in [(0, 0, 0), (w - 1, h - 1, 3), (w / 2, h / 3, 1)] {
        let (tx, ty) = sample_texel(x, y, s);
        let o = (ty * 2 * w) as usize * cpp + tx as usize * cpp;
        assert_eq!(
            unpack(f.output, &img[o..o + cpp]),
            as_stored(f, edge_samples(x, y, s)),
            "{what}: sample {s} of ({x}, {y})"
        );
    }
}

/// A pixel as an RT of `f`'s output format keeps it (R16F: red, 0, 0, 1).
fn as_stored(f: &Fmt, v: Px) -> Px {
    let (_, n) = image_format(f.output).unwrap();
    core::array::from_fn(|c| {
        if c < n {
            v[c]
        } else if c == 3 {
            1.0
        } else {
            0.0
        }
    })
}

/* ---- the tests ----------------------------------------------------------- */

/// GL_MAX_SAMPLES is V3D_MAX_SAMPLES, 4, and glGetInternalformativ lists
/// the one count 4 for every 16F colour format: Mesa's TLB resolves 16F
/// (`v3d_format_supports_tlb_msaa_resolve`), so they are multisample-
/// renderable with no count but 4.
#[test]
fn the_16f_formats_list_four_samples() {
    let _g = rig();
    assert_eq!(geti(GL_MAX_SAMPLES), 4);
    for f in DEQP_16F.iter().chain([&RGB16F]) {
        assert_eq!(sample_counts(f.gl), (GL_NO_ERROR, vec![4]), "{:#x}", f.gl);
    }
}

/// 1, 2, 3 and 4 samples all store 4 (ES 3.0.6 4.4.2.1: at least the
/// request); 5 is past GL_MAX_SAMPLES.
#[test]
fn the_16f_formats_store_four_samples_for_two_and_four() {
    let _g = rig();
    for f in DEQP_16F.iter().chain([&RGB16F]) {
        for n in 1..=4 {
            let fbo = framebuffer(n, f.gl, 8, 8).unwrap_or_else(|e| panic!("{:#x} x{n}: {e:#x}", f.gl));
            assert_eq!(rb_samples(fbo.rb), 4, "{:#x} x{n}", f.gl);
        }
        assert_eq!(framebuffer(5, f.gl, 8, 8).err(), Some(GL_INVALID_OPERATION), "{:#x}", f.gl);
    }
}

#[test]
fn r16f_4x_job_resolve_and_readback() {
    run_4x(&R16F, 8, 8);
}

#[test]
fn rg16f_4x_job_resolve_and_readback() {
    run_4x(&RG16F, 8, 8);
}

#[test]
fn rgba16f_4x_job_resolve_and_readback() {
    run_4x(&RGBA16F, 8, 8);
}

#[test]
fn rgb16f_4x_job_resolve_and_readback() {
    run_4x(&RGB16F, 8, 8);
}

/// A size that is no multiple of a tile or a UIF block (dEQP's cases are
/// not either), for the 2-byte and the 8-byte sample.
#[test]
fn odd_sizes_4x_job_resolve_and_readback() {
    run_4x(&R16F, 37, 29);
    run_4x(&RGBA16F, 19, 13);
}

/// R32F, RG32F, RGBA32F and R11F_G11F_B10F: colour-renderable only with
/// GL_EXT_color_buffer_float (ES 3.0.6 table 3.13), which this build does
/// not list, so dEQP's fbo.msaa rows of them are NotSupported ("Format not
/// supported", es3fFboTestUtil checkFormatSupport) before a sample count is
/// asked, and the GL core gives them no renderbuffer storage, multisampled
/// or not: GL_INVALID_ENUM (ES 3.0.6 4.4.2.1). glGetInternalformativ says
/// GL_INVALID_ENUM too (6.1.15: not colour-, depth- or stencil-renderable).
#[test]
fn float32_and_r11g11b10_are_not_renderbuffer_formats_here() {
    let _g = rig();
    // SAFETY: plain GL calls; the strings are static.
    let listed = unsafe {
        let mut n = 0;
        glGetIntegerv(GL_NUM_EXTENSIONS, &mut n);
        (0..n as GLuint).any(|i| {
            let s = glGetStringi(GL_EXTENSIONS, i);
            !s.is_null() && CStr::from_ptr(s as *const c_char).to_bytes() == b"GL_EXT_color_buffer_float"
        })
    };
    assert!(!listed, "GL_EXT_color_buffer_float is not listed in this build");
    for f in [GL_R32F, GL_RG32F, GL_RGBA32F, GL_R11F_G11F_B10F] {
        for n in [0, 4] {
            assert_eq!(framebuffer(n, f, 8, 8).err(), Some(GL_INVALID_ENUM), "{f:#x} x{n}");
        }
        assert_eq!(sample_counts(f).0, GL_INVALID_ENUM, "{f:#x}");
    }
}
