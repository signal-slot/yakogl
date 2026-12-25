// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3 `fbo.msaa.{2,4}_samples.*` on the V3D 4.2 (Raspberry Pi 4,
//! reTerminal CM4) with `msaa-fbo`, every format that is not float: the nine
//! colour formats (rgba8, srgb8_alpha8, rgb10_a2, rgba4, rgb5_a1, rgb8,
//! rgb565, rg8, r8) and the six depth/stencil ones with an RGBA8 colour
//! (depth_component32f/24/16, depth32f_stencil8, depth24_stencil8,
//! stencil_index8). HOST-ONLY: no GPU runs. Plan #592 / issue #339 (RC8,
//! families RC8-msaa-fail and RC8-ns-gap-max-samples). The float colour
//! formats are GL_EXT_color_buffer_float's, not exposed on the V3D, and stay
//! NotSupported; the 8-sample rows are NotSupported because no format reports
//! 8 (`eight_samples_is_not_reported`).
//!
//! Each row replays `BasicFboMultisampleCase::render`
//! (es3fFboMultisampleTests.cpp): a 119x131 4x framebuffer and a 1x one,
//! glClearBufferfi of depth/stencil, a gradient and eight flat quads (depth
//! GL_ALWAYS, stencil GL_INCR), one GL_NEAREST resolve blit of every buffer
//! the formats have, the depth and stencil visualisation into the 1x
//! framebuffer and its glReadPixels. It runs through the GL core, the real
//! V3D back end (`yakogl_backend_v3d`) and the REAL job builder
//! (driver/src/v3d/v3d_job.c with v3d_frame.c, v3d_tex.c and the Mesa tiling,
//! built with `cc` and loaded with `dlopen`, as tests/es3_fbo_r32i_v3d.rs
//! does). The checks read the lists each kick submits, decoded with Mesa
//! 26.2.1's v3d_packet.xml:
//!
//! 1. The API: glRenderbufferStorageMultisample takes the format with no
//!    error, 2 samples round up to 4 (Mesa's v3d_screen.c answers 4 alone),
//!    both framebuffers are complete, and nothing in the case raises an error.
//! 2. The 4x job: TILE_BINNING_MODE_CFG and TILE_RENDERING_MODE_CFG_COMMON
//!    both 4x, with RT 0's bpp as the maximum; RT 0's internal type, bpp and
//!    clamp as Mesa gives the format (v3dx_format_table.c:220-270,
//!    v3dx_rcl.c:396-407): type 8 at 32 bpp for the formats of 8 bits or
//!    fewer a channel, 16F at 64 bpp for srgb8_alpha8 (clamp NORM) and
//!    rgb10_a2 (clamp NONE). Mesa keeps rgba4, rgb5_a1, rgb565, rg8 and r8
//!    in their own output formats (ABGR4444, ABGR1555, BGR565, RG8, R8;
//!    rgb8 is R8G8B8X8, RGBA8: v3dx_format_table.c:66-85), all type 8 at
//!    32 bpp; yakogl keeps them as RGBA8
//!    because the GL core stores them as RGBA8888 (src/gl/framebuffer.rs
//!    `renderbuffer_surf_format`). RT 0 is stored twice in this order, as
//!    Mesa's store_general does per surface (v3dx_rcl.c:127-170): its samples
//!    (ALL_SAMPLES, UIF without the XOR, the output format) and the resolve
//!    (4X, raster, the output format). Nothing is loaded: a new
//!    renderbuffer holds nothing to keep.
//! 3. The colour resolve: the stand-in TLB (`tlb_stand_in`, in the
//!    platform's submit) writes a known image into the 4X store's raster.
//!    The 1x framebuffer's glReadPixels returns exactly that image, with
//!    the channels a format lacks read as ES 3.0 4.3.2 says.
//! 4. The depth/stencil: one D24S8 buffer for every format, tile-buffer depth
//!    type 24. Mesa takes depth_16 or depth_32f for a D16 or D32F zsbuf
//!    (v3dx_rcl.c:719-727); yakogl does the same at 1x, not only at 4x. It
//!    is stored with ALL_SAMPLES (Z+Stencil, or Stencil alone for
//!    stencil_index8) and never loaded in the 4x job. The stand-in TLB writes
//!    a different word for every sample of every pixel into it. The resolve
//!    blit's depth and stencil are read as sample 0
//!    (`v3d_depth_resolve` / `v3d_stencil_resolve` of a 4x buffer:
//!    src/v3d/backend.rs `zs_msaa_sample0`, texel (2x, 2y) of the 4x layout,
//!    the address Mesa's texelFetch of a multisample texture reads,
//!    v3d_nir_lower_txf_ms.c) and written into the 1x buffer. The
//!    visualisation's 1x job loads that buffer with SAMPLE_0, and its words
//!    are sample 0 for each plane the format has.
//!
//! Point 4 failed before `zs_msaa_sample0`: both CPU resolves answered 1
//! for a 4x buffer, so the GL core left the 1x depth and stencil at the
//! clear it gave them, and the visualisation's job loaded nothing. The
//! board would then have drawn every depth and stencil step of the
//! fbo.msaa depth/stencil rows. What no host test can see: the pixels the
//! silicon draws and the sample order its TLB really stores (BOARD-UNVERIFIED:
//! no Pi 4 or reTerminal run of these rows with msaa-fbo yet).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,msaa-fbo --test es3_fbo_msaa_formats_v3d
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
use yakogl::gl::es3::glClearBufferfi;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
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

/* ---- the platform: a first-fit heap, jobs that finish at once ------------- */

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
    allocs: BTreeMap<u64, Alloc>,
    kicks: Vec<Kick>,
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
        tlb_stand_in(p, &rcl, &tile);
        p.kicks.push(Kick { rcl, tile, bcl });
        p.kicks.len() as i64
    })
}

/// `n` writable bytes at `gpu`, when one allocation holds them all.
fn cpu_at(p: &mut Platform, gpu: u64, n: usize) -> Option<*mut u8> {
    let (base, a) = p.allocs.range_mut(..=gpu).next_back()?;
    let lo = (gpu - base) as usize;
    (lo.checked_add(n)? <= a.size).then(|| (a.mem.as_mut_ptr() as *mut u8).wrapping_add(lo))
}

/// What the TLB would have stored, for the two stores the host checks the
/// GL core reads back: a 4x job's ALL_SAMPLES store of Z/S gets
/// [`zs_word`] for every sample (in the 4x layout `zs_buf` gives it, sample
/// s of pixel (x, y) at texel (2x + (s & 1), 2y + (s >> 1)): the address
/// Mesa's texelFetch of a multisample texture reads, v3d_nir_lower_txf_ms.c),
/// and its 4X (resolve) store of RT 0 into a raster image gets
/// [`resolved_rgba`] in the store's output format. Everything else is left
/// as the host's memory holds it (nothing is drawn).
fn tlb_stand_in(p: &mut Platform, rcl: &[u8], tile: &[u8]) {
    let Some(common) = decode(rcl).into_iter().find(|d| d.name == "Tile Rendering Mode Cfg (Common)") else {
        return;
    };
    if common.get("Multisample Mode (4x)") != 1 {
        return;
    }
    let (w, h) = (common.get("Image Width (pixels)") as u32, common.get("Image Height (pixels)") as u32);
    for st in named(&decode(tile), "Store Tile Buffer General") {
        let (buf, dec, addr) = (st.get("Buffer to Store"), st.get("Decimate mode"), st.get("Address"));
        if matches!(buf, BUF_Z | BUF_S | BUF_ZS) && dec == DECIMATE_ALL_SAMPLES {
            assert_eq!(st.get("Output Image Format"), OUT_D24S8, "a 4x Z/S store is D24S8");
            let mut l = V3dTexLayout::default();
            // SAFETY: `l` is a live layout to fill.
            assert!(unsafe { v3d_tex_layout_msaa(w, h, 4, &mut l) });
            if l.slices[0].tiling == V3D_TEX_TILING_UIF_XOR {
                l.slices[0].tiling = V3D_TEX_TILING_UIF_NO_XOR;
            }
            assert_eq!(st.get("Memory Format"), u64::from(l.slices[0].tiling), "the 4x Z/S layout's tiling");
            let (fw, fh) = (2 * w, 2 * h);
            let mut src = vec![0u32; (fw * fh) as usize];
            for y in 0..fh {
                for x in 0..fw {
                    src[(y * fw + x) as usize] = zs_word(x / 2, y / 2, (x & 1) | (y & 1) << 1);
                }
            }
            let image = cpu_at(p, addr, l.size as usize).expect("the 4x Z/S buffer");
            // SAFETY: `image` holds the laid-out level; `src` holds `fh` rows of `fw` words.
            assert!(unsafe { v3d_tex_store_box(image, &l, 0, 0, 0, fw, fh, src.as_ptr() as *const u8, fw * 4) });
        }
        if buf == 0 && dec == DECIMATE_4X && st.get("Memory Format") == MEMORY_RASTER {
            let stride = st.get("Height in UB or Stride") as usize;
            let out = st.get("Output Image Format") as u32;
            let image = cpu_at(p, addr, stride * h as usize).expect("the resolve image");
            for y in 0..h {
                for x in 0..w {
                    let [r, g, b, a] = resolved_rgba(x, y);
                    let word = match out {
                        V3D_OUTPUT_IMAGE_FORMAT_RGBA8 | V3D_OUTPUT_IMAGE_FORMAT_SRGB8_ALPHA8 => {
                            u32::from_le_bytes([r, g, b, a])
                        }
                        V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2 => {
                            let f = |v: u8, max: u32| if v != 0 { max } else { 0 };
                            f(r, 1023) | f(g, 1023) << 10 | f(b, 1023) << 20 | f(a, 3) << 30
                        }
                        _ => panic!("a resolve in output image format {out}"),
                    };
                    // SAFETY: inside the `stride * h` bytes found above.
                    unsafe { (image.add(y as usize * stride + x as usize * 4) as *mut u32).write_unaligned(word) };
                }
            }
        }
    }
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
const FLAT_VS: &str =
    "#version 300 es\nin highp vec4 a_position;\nvoid main (void)\n{\n    gl_Position = a_position;\n}\n";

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

/* ---- the packet enums the checks read (v3d_packet.xml) -------------------- */

/// "Buffer to Store" / "Buffer to Load": Z, Stencil, Z+Stencil.
const BUF_Z: u64 = 9;
const BUF_S: u64 = 10;
const BUF_ZS: u64 = 11;
/// "Decimate Mode": sample 0, 4x, all samples.
const DECIMATE_SAMPLE_0: u64 = 0;
const DECIMATE_4X: u64 = 1;
const DECIMATE_ALL_SAMPLES: u64 = 3;
/// "Output Image Format" d24s8.
const OUT_D24S8: u64 = 43;
/// "Memory Format" raster.
const MEMORY_RASTER: u64 = 0;
/// "Internal Depth Type" depth_24.
const DEPTH_24: u64 = 1;

/* ---- what the stand-in TLB stores ----------------------------------------- */

/// The D24S8 word of sample `s` of pixel (x, y) of a 4x Z/S buffer: depth
/// x | y << 8 | (s + 1) << 16 (24 bits, every sample of every pixel its
/// own), stencil x + 2y + 64s (8 bits).
fn zs_word(x: u32, y: u32, s: u32) -> u32 {
    let depth = (x | y << 8 | (s + 1) << 16) & 0xff_ffff;
    let stencil = (x + 2 * y + 64 * s) & 0xff;
    depth << 8 | stencil
}

/// The resolved colour of pixel (x, y), each channel 0 or 255 (exact in
/// every format of the case): R x & 1, G y & 1, B x & 2, A y & 2.
fn resolved_rgba(x: u32, y: u32) -> [u8; 4] {
    let on = |b: bool| if b { 255 } else { 0 };
    [on(x & 1 != 0), on(y & 1 != 0), on(x & 2 != 0), on(y & 2 != 0)]
}

/* ---- the dEQP case (es3fFboMultisampleTests.cpp BasicFboMultisampleCase) -- */

/// fbo.msaa's size.
const W: GLsizei = 119;
const H: GLsizei = 131;

/// dEQP's `GradientShader` (es3fFboTestUtil.cpp), float output.
const GRAD_VS: &str = "#version 300 es\nin highp vec4 a_position;\nin highp vec4 a_coord;\nout highp vec4 v_coord;\n\
                       void main (void)\n{\n    gl_Position = a_position;\n    v_coord = a_coord;\n}\n";
const GRAD_FS: &str = "#version 300 es\nin highp vec4 v_coord;\nlayout(location = 0) out highp vec4 o_color;\n\
                       uniform highp vec4 u_gradientMin;\nuniform highp vec4 u_gradientMax;\nvoid main (void)\n{\n\
                       \x20   highp float x = v_coord.x;\n    highp float y = v_coord.y;\n\
                       \x20   highp float f0 = (x + y) * 0.5;\n    highp float f1 = 0.5 + (x - y) * 0.5;\n\
                       \x20   highp vec4 fv = vec4(f0, f1, 1.0f-f0, 1.0f-f1);\n\
                       \x20   o_color = vec4(u_gradientMin + (u_gradientMax-u_gradientMin)*fv);\n}\n";

/// One run of the case: the GL errors at its checkpoints, the sample count
/// and status of each framebuffer, the kicks, and the 1x destination's
/// pixels as glReadPixels(GL_RGBA, GL_UNSIGNED_BYTE) gives them.
struct Run {
    storage: [GLenum; 2],
    samples: [GLint; 2],
    status: [GLenum; 2],
    draw_err: GLenum,
    blit_err: GLenum,
    end_err: GLenum,
    kicks: Vec<Kick>,
    pixels: Vec<u8>,
    /// The D24S8 words of the 1x depth/stencil buffer the last kick loads,
    /// read before the renderbuffers go.
    zs_1x: Option<Vec<u32>>,
}

/// A `W` x `H` renderbuffer of `f` at `samples`: its name, the storage
/// call's error and GL_RENDERBUFFER_SAMPLES.
fn storage(samples: GLsizei, f: GLenum) -> (GLuint, GLenum, GLint) {
    let (mut rb, mut got) = (0, -1);
    // SAFETY: plain GL calls; one name and one GLint out.
    unsafe {
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorageMultisample(GL_RENDERBUFFER, samples, f, W, H);
        let e = err();
        glGetRenderbufferParameteriv(GL_RENDERBUFFER, GL_RENDERBUFFER_SAMPLES, &mut got);
        (rb, e, got)
    }
}

fn has_depth(ds: GLenum) -> bool {
    matches!(
        ds,
        GL_DEPTH_COMPONENT16
            | GL_DEPTH_COMPONENT24
            | GL_DEPTH_COMPONENT32F
            | GL_DEPTH24_STENCIL8
            | GL_DEPTH32F_STENCIL8
    )
}

fn has_stencil(ds: GLenum) -> bool {
    matches!(ds, GL_STENCIL_INDEX8 | GL_DEPTH24_STENCIL8 | GL_DEPTH32F_STENCIL8)
}

/// `BasicFboMultisampleCase::render` for colour format `color` and
/// depth/stencil format `ds` (GL_NONE: none) at `samples`: the 4x and the
/// 1x framebuffer, the depth/stencil clear, the gradient and eight flat
/// quads (depth GL_ALWAYS, stencil GL_INCR), the resolve blit of every
/// buffer the formats have (GL_NEAREST), the depth and stencil
/// visualisation into the 1x framebuffer, and its glReadPixels. The quads'
/// colours and corners are fixed (dEQP's come from de::Random(9); the host
/// draws no pixel, so only their count and state reach a check).
fn run_case(color: GLenum, ds: GLenum, samples: GLsizei) -> Run {
    let (depth, stencil) = (has_depth(ds), has_stencil(ds));
    let grad = link(GRAD_VS, GRAD_FS);
    let flat = link(FLAT_VS, &flat_fs("vec4"));
    let mut run = Run {
        storage: [0; 2],
        samples: [0; 2],
        status: [0; 2],
        draw_err: 0,
        blit_err: 0,
        end_err: 0,
        kicks: Vec::new(),
        pixels: vec![0xAA; (W * H * 4) as usize],
        zs_1x: None,
    };
    let mut fbos = [0; 2];
    let mut rbs = Vec::new();
    // SAFETY: plain GL calls on names this function makes; the pixel buffer
    // holds W x H RGBA bytes.
    unsafe {
        for (n, fbo) in fbos.iter_mut().enumerate() {
            let s = if n == 0 { samples } else { 0 };
            let (c, e, got) = storage(s, color);
            rbs.push(c);
            (run.storage[n], run.samples[n]) = (e, got);
            let mut d = 0;
            if depth || stencil {
                let (r, e2, got2) = storage(s, ds);
                d = r;
                rbs.push(r);
                if run.storage[n] == GL_NO_ERROR {
                    run.storage[n] = e2;
                }
                assert_eq!(got2, got, "{ds:#x}: the colour's sample count");
            }
            glGenFramebuffers(1, fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, *fbo);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, c);
            if depth {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, d);
            }
            if stencil {
                glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, d);
            }
            run.status[n] = glCheckFramebufferStatus(GL_FRAMEBUFFER);
        }
        glBindFramebuffer(GL_FRAMEBUFFER, fbos[0]);
        glViewport(0, 0, W, H);
        glClearBufferfi(GL_DEPTH_STENCIL, 0, 1.0, 0);
        glEnable(GL_DEPTH_TEST);
        glUseProgram(grad);
        uniform4(grad, "u_gradientMin", [0.0; 4]);
        uniform4(grad, "u_gradientMax", [1.0; 4]);
        draw_quad(grad, [-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]);
        glDepthFunc(GL_ALWAYS);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 0, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_INCR);
        for q in 0..8 {
            let t = q as f32 / 8.0;
            glUseProgram(flat);
            uniform4(flat, "u_color", [t, 1.0 - t, 0.5, 0.75]);
            draw_quad(flat, [-1.0 + t, -0.9, -0.5 + t], [0.8 - t, 0.7, 0.3]);
        }
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_STENCIL_TEST);
        run.draw_err = err();
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, fbos[1]);
        let mask = GL_COLOR_BUFFER_BIT
            | if depth { GL_DEPTH_BUFFER_BIT } else { 0 }
            | if stencil { GL_STENCIL_BUFFER_BIT } else { 0 };
        glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, mask, GL_NEAREST);
        run.blit_err = err();
        glBindFramebuffer(GL_READ_FRAMEBUFFER, fbos[1]);
        if depth {
            glEnable(GL_DEPTH_TEST);
            glDepthFunc(GL_LESS);
            glDepthMask(0);
            glColorMask(0, 0, 1, 0);
            for n in 0..8 {
                glUseProgram(flat);
                uniform4(flat, "u_color", [0.0, 0.0, n as f32 / 7.0, 1.0]);
                let d = -1.0 + 0.25 * n as f32;
                draw_quad(flat, [-1.0, -1.0, d], [1.0, 1.0, d]);
            }
            glDisable(GL_DEPTH_TEST);
        }
        if stencil {
            glEnable(GL_STENCIL_TEST);
            glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
            glColorMask(0, 1, 0, 0);
            for n in 0..4 {
                glStencilFunc(GL_EQUAL, n, 0xff);
                glUseProgram(flat);
                uniform4(flat, "u_color", [0.0, n as f32 / 3.0, 0.0, 1.0]);
                draw_quad(flat, [-1.0, -1.0, 0.0], [1.0, 1.0, 0.0]);
            }
            glDisable(GL_STENCIL_TEST);
        }
        glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, run.pixels.as_mut_ptr() as *mut c_void);
        run.end_err = err();
        run.kicks = kicks();
        run.zs_1x = run.kicks.last().and_then(zs_load).map(|d| zs_1x_words(d.get("Address")));
        /* back to the state the rig starts from */
        glColorMask(1, 1, 1, 1);
        glDepthMask(1);
        glDepthFunc(GL_LESS);
        glStencilFunc(GL_ALWAYS, 0, 0xff);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(2, fbos.as_ptr());
        glDeleteRenderbuffers(rbs.len() as GLsizei, rbs.as_ptr());
        glUseProgram(0);
        glDeleteProgram(grad);
        glDeleteProgram(flat);
        glFinish();
    }
    run
}

/* ---- the checks ------------------------------------------------------------ */

/// A colour format of fbo.msaa: the tile buffer's internal type, bpp and
/// clamp Mesa gives it (v3dx_format_table.c:220-270 for the type and bpp of
/// the format's output image format, v3dx_rcl.c:396-407 for the clamp), the
/// output image format yakogl keeps its samples and its resolve in, and the
/// channels glReadPixels reads (a missing colour 0, a missing alpha 255).
struct Colour {
    f: GLenum,
    internal_type: u32,
    bpp: u32,
    clamp: u32,
    output: u32,
    /// R, G, B, A present.
    channels: [bool; 4],
}

const fn colour(f: GLenum, channels: [bool; 4]) -> Colour {
    /* every format of 8 bits or fewer a channel is the GL core's RGBA8888
     * surface (src/gl/framebuffer.rs renderbuffer_surf_format), an
     * untyped job's RGBA8 target; Mesa's own output formats for them
     * (ABGR4444, ABGR1555, BGR565, RGB8, RG8, R8) all take internal type 8
     * at 32 bpp too */
    Colour {
        f,
        internal_type: V3D_INTERNAL_TYPE_8,
        bpp: V3D_INTERNAL_BPP_32,
        clamp: V3D_RENDER_TARGET_CLAMP_NONE,
        output: V3D_OUTPUT_IMAGE_FORMAT_RGBA8,
        channels,
    }
}

const RGBA: [bool; 4] = [true; 4];
const RGB: [bool; 4] = [true, true, true, false];

/// The nine colour formats of fbo.msaa that are not float
/// (GL_EXT_color_buffer_float's are not exposed on the V3D).
const COLOURS: &[(&str, Colour)] = &[
    ("rgba8", colour(GL_RGBA8, RGBA)),
    (
        "srgb8_alpha8",
        Colour {
            f: GL_SRGB8_ALPHA8,
            internal_type: V3D_INTERNAL_TYPE_16F,
            bpp: V3D_INTERNAL_BPP_64,
            clamp: V3D_RENDER_TARGET_CLAMP_NORM,
            output: V3D_OUTPUT_IMAGE_FORMAT_SRGB8_ALPHA8,
            channels: RGBA,
        },
    ),
    (
        "rgb10_a2",
        Colour {
            f: GL_RGB10_A2,
            internal_type: V3D_INTERNAL_TYPE_16F,
            bpp: V3D_INTERNAL_BPP_64,
            clamp: V3D_RENDER_TARGET_CLAMP_NONE,
            output: V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2,
            channels: RGBA,
        },
    ),
    ("rgba4", colour(GL_RGBA4, RGBA)),
    ("rgb5_a1", colour(GL_RGB5_A1, RGBA)),
    ("rgb8", colour(GL_RGB8, RGB)),
    ("rgb565", colour(GL_RGB565, RGB)),
    ("rg8", colour(GL_RG8, [true, true, false, false])),
    ("r8", colour(GL_R8, [true, false, false, false])),
];

/// The 4x job of a case: its only 4x kick, and what its lists say about
/// RT 0. Asserted: one 4x kick, the first of the case; one RT; the binning
/// and rendering configs both 4x with the RT's bpp as the maximum; RT 0's
/// internal type, bpp and clamp; no load (nothing was kept before); RT 0
/// stored twice, in this order: its samples (ALL_SAMPLES, UIF without the
/// XOR, the output format) and the resolve (4X, raster, the output format).
fn check_4x_job(name: &str, c: &Colour, r: &Run) -> Vec<Dec> {
    let ms: Vec<&Kick> = r
        .kicks
        .iter()
        .filter(|k| {
            named(&decode(&k.rcl), "Tile Rendering Mode Cfg (Common)")
                .first()
                .is_some_and(|d| d.get("Multisample Mode (4x)") == 1)
        })
        .collect();
    assert_eq!(ms.len(), 1, "{name}: one 4x kick of {}", r.kicks.len());
    assert!(core::ptr::eq(ms[0], &r.kicks[0]), "{name}: the 4x job is the case's first");
    let k = ms[0];
    let bin = named(&decode(&k.bcl), "Tile Binning Mode Cfg").into_iter().cloned().collect::<Vec<_>>();
    assert_eq!(bin.len(), 1, "{name}");
    assert_eq!(bin[0].get("Multisample Mode (4x)"), 1, "{name}: binning 4x");
    assert_eq!(bin[0].get("Number of Render Targets"), 0, "{name}: one RT (count minus one)");
    assert_eq!(bin[0].get("Maximum BPP of all render targets"), u64::from(c.bpp), "{name}: binning bpp");
    let rcl = decode(&k.rcl);
    let common = named(&rcl, "Tile Rendering Mode Cfg (Common)");
    assert_eq!(common[0].get("Number of Render Targets"), 0, "{name}");
    assert_eq!(common[0].get("Maximum BPP of all render targets"), u64::from(c.bpp), "{name}: rendering bpp");
    assert_eq!(
        (common[0].get("Image Width (pixels)"), common[0].get("Image Height (pixels)")),
        (W as u64, H as u64),
        "{name}"
    );
    let color = named(&rcl, "Tile Rendering Mode Cfg (Color)");
    assert_eq!(color.len(), 1, "{name}");
    assert_eq!(
        (
            color[0].get("Render Target 0 Internal Type"),
            color[0].get("Render Target 0 Internal BPP"),
            color[0].get("Render Target 0 Clamp")
        ),
        (u64::from(c.internal_type), u64::from(c.bpp), u64::from(c.clamp)),
        "{name}: RT 0's type, bpp and clamp"
    );
    let tile = decode(&k.tile);
    assert!(named(&tile, "Load Tile Buffer General").is_empty(), "{name}: nothing loaded");
    let rt0: Vec<&Dec> =
        named(&tile, "Store Tile Buffer General").into_iter().filter(|s| s.get("Buffer to Store") == 0).collect();
    assert_eq!(rt0.len(), 2, "{name}: RT 0 stored twice");
    let (kept, resolve) = (rt0[0], rt0[1]);
    assert_eq!(kept.get("Decimate mode"), DECIMATE_ALL_SAMPLES, "{name}: the samples first");
    assert_eq!(kept.get("Memory Format"), u64::from(V3D_TEX_TILING_UIF_NO_XOR), "{name}: samples in UIF");
    assert_eq!(kept.get("Output Image Format"), u64::from(c.output), "{name}: samples' format");
    assert_eq!(resolve.get("Decimate mode"), DECIMATE_4X, "{name}: then the resolve");
    assert_eq!(resolve.get("Memory Format"), MEMORY_RASTER, "{name}: resolve into a raster image");
    assert_eq!(resolve.get("Output Image Format"), u64::from(c.output), "{name}: resolve's format");
    assert!(resolve.get("Height in UB or Stride") >= W as u64 * 4, "{name}: a row of 4-byte pixels");
    assert_ne!(kept.get("Address"), resolve.get("Address"), "{name}");
    tile
}

/// What every case answers through the API: both storages accepted, the
/// 4x one with 4 samples (2 rounds up to 4, Mesa's v3d_screen.c has only
/// 4), the 1x one with 0, both framebuffers complete, and no error in the
/// draws, the blit or the end.
fn check_api(name: &str, samples: GLsizei, r: &Run) {
    assert_eq!(r.storage, [GL_NO_ERROR; 2], "{name} at {samples}: storage");
    assert_eq!(r.samples, [4, 0], "{name} at {samples}: GL_RENDERBUFFER_SAMPLES");
    assert_eq!(r.status, [GL_FRAMEBUFFER_COMPLETE; 2], "{name} at {samples}");
    assert_eq!(
        (r.draw_err, r.blit_err, r.end_err),
        (GL_NO_ERROR, GL_NO_ERROR, GL_NO_ERROR),
        "{name} at {samples}: draw, blit, end; {:?}",
        with_platform(|p| p.log.clone())
    );
}

/// fbo.msaa.{2,4}_samples.<colour>: the API, the 4x job, and the 1x
/// destination's pixels equal to what the 4X store resolved (the stand-in
/// TLB's [`resolved_rgba`]), the format's missing channels read as ES 3.0
/// 4.3.2 says.
fn colour_case(name: &str, samples: GLsizei) {
    let c = &COLOURS.iter().find(|c| c.0 == name).expect("a colour of the table").1;
    let _g = rig();
    let r = run_case(c.f, GL_NONE, samples);
    check_api(name, samples, &r);
    check_4x_job(name, c, &r);
    assert_eq!(r.kicks.len(), 1, "{name}: the 4x job alone");
    let mut bad = Vec::new();
    for y in 0..H as u32 {
        for x in 0..W as u32 {
            let want = resolved_rgba(x, y);
            let want: [u8; 4] = core::array::from_fn(|i| match (c.channels[i], i) {
                (true, _) => want[i],
                (false, 3) => 255,
                (false, _) => 0,
            });
            let i = ((y * W as u32 + x) * 4) as usize;
            if r.pixels[i..i + 4] != want {
                bad.push(((x, y), r.pixels[i..i + 4].to_vec(), want));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{name} at {samples}: {} pixels differ from the resolve, first {:?}",
        bad.len(),
        &bad[..bad.len().min(4)]
    );
}

/// The depth/stencil formats of fbo.msaa (with an RGBA8 colour).
const DS: &[(&str, GLenum)] = &[
    ("depth_component32f", GL_DEPTH_COMPONENT32F),
    ("depth_component24", GL_DEPTH_COMPONENT24),
    ("depth_component16", GL_DEPTH_COMPONENT16),
    ("depth32f_stencil8", GL_DEPTH32F_STENCIL8),
    ("depth24_stencil8", GL_DEPTH24_STENCIL8),
    ("stencil_index8", GL_STENCIL_INDEX8),
];

/// The kick's load of depth and/or stencil, if any (one at most).
fn zs_load(k: &Kick) -> Option<Dec> {
    let lt = decode(&k.tile);
    let loads: Vec<&Dec> = named(&lt, "Load Tile Buffer General")
        .into_iter()
        .filter(|s| matches!(s.get("Buffer to Load"), BUF_Z | BUF_S | BUF_ZS))
        .collect();
    assert!(loads.len() <= 1, "one Z/S load at most: {loads:?}");
    loads.first().map(|d| (*d).clone())
}

/// The D24S8 words of a 1x depth/stencil buffer at `addr` (laid out as
/// `zs_buf` lays a 1x one out: one level, 4 bytes a pixel, the XOR dropped).
fn zs_1x_words(addr: u64) -> Vec<u32> {
    let mut l = V3dTexLayout::default();
    // SAFETY: `l` is a live layout to fill.
    assert!(unsafe { v3d_tex_layout(W as u32, H as u32, 1, 4, &mut l) });
    if l.slices[0].tiling == V3D_TEX_TILING_UIF_XOR {
        l.slices[0].tiling = V3D_TEX_TILING_UIF_NO_XOR;
    }
    let image = with_platform(|p| bytes_at(p, addr, l.size as usize)).expect("the 1x Z/S buffer");
    let mut words = vec![0u32; (W * H) as usize];
    // SAFETY: `image` holds the level; `words` holds H rows of W words.
    assert!(unsafe {
        v3d_tex_load_box(image.as_ptr(), &l, 0, 0, 0, W as u32, H as u32, words.as_mut_ptr() as *mut u8, W as u32 * 4)
    });
    words
}

/// fbo.msaa.{2,4}_samples.<depth/stencil>: the API; the 4x job as for
/// RGBA8, its depth/stencil one D24S8 buffer (tile-buffer depth type 24 for
/// every format) stored with ALL_SAMPLES in its 4x layout, never loaded; the
/// resolve blit's depth and stencil read as sample 0 of each pixel
/// (`v3d_depth_resolve` / `v3d_stencil_resolve` of a 4x buffer) and written
/// into the 1x buffer, which the last 1x job (the visualisation) loads with
/// SAMPLE_0: its words hold the stand-in TLB's sample 0 for each plane the
/// format has. The colour resolve reaches the 1x colour as in
/// [`colour_case`] (the visualisation draws no pixel on the host).
fn ds_case(name: &str, samples: GLsizei) {
    let ds = DS.iter().find(|d| d.0 == name).expect("a format of the table").1;
    let _g = rig();
    let r = run_case(GL_RGBA8, ds, samples);
    check_api(name, samples, &r);
    let tile = check_4x_job(name, &COLOURS[0].1, &r);
    let common = named(&decode(&r.kicks[0].rcl), "Tile Rendering Mode Cfg (Common)")[0].clone();
    assert_eq!(common.get("Internal Depth Type"), DEPTH_24, "{name}: a D24S8 tile buffer");
    let zs: Vec<&Dec> = named(&tile, "Store Tile Buffer General")
        .into_iter()
        .filter(|s| matches!(s.get("Buffer to Store"), BUF_Z | BUF_S | BUF_ZS))
        .collect();
    let want_buf = if has_depth(ds) { BUF_ZS } else { BUF_S };
    assert_eq!(zs.len(), 1, "{name}: one Z/S store");
    assert_eq!(
        (zs[0].get("Buffer to Store"), zs[0].get("Decimate mode"), zs[0].get("Output Image Format")),
        (want_buf, DECIMATE_ALL_SAMPLES, OUT_D24S8),
        "{name}: the 4x Z/S kept"
    );
    /* the last kick: the 1x visualisation, its Z/S loaded from the
     * resolve's destination */
    let last = r.kicks.last().expect("a kick");
    let lc = named(&decode(&last.rcl), "Tile Rendering Mode Cfg (Common)")[0].clone();
    assert_eq!(lc.get("Multisample Mode (4x)"), 0, "{name}: the visualisation is 1x");
    let load = zs_load(last).unwrap_or_else(|| panic!("{name}: the resolved Z/S loaded"));
    assert_eq!(
        (load.get("Buffer to Load"), load.get("Decimate mode"), load.get("Input Image Format")),
        (want_buf, DECIMATE_SAMPLE_0, OUT_D24S8),
        "{name}"
    );
    assert_ne!(load.get("Address"), zs[0].get("Address"), "{name}: the 1x buffer is its own");
    let words = r.zs_1x.as_ref().expect("read with the load");
    let mut bad = Vec::new();
    for y in 0..H as u32 {
        for x in 0..W as u32 {
            let (got, s0) = (words[(y * W as u32 + x) as usize], zs_word(x, y, 0));
            /* the GL core moves depth as a float (d / 0xffffff) and writes it
             * back at the format's precision: within one step of it */
            let step = if ds == GL_DEPTH_COMPONENT16 { 1.0 / 65535.0 } else { 1.0 / 16_777_215.0 };
            let (gd, wd) = ((got >> 8) as f64 / 16_777_215.0, (s0 >> 8) as f64 / 16_777_215.0);
            let depth_ok = !has_depth(ds) || (gd - wd).abs() <= step;
            let stencil_ok = !has_stencil(ds) || (got & 0xff) == (s0 & 0xff);
            if !(depth_ok && stencil_ok) {
                bad.push(((x, y), got, s0));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "{name} at {samples}: {} pixels of the 1x Z/S are not sample 0, first (pixel, got, sample 0) {:x?}",
        bad.len(),
        &bad[..bad.len().min(4)]
    );
    for y in 0..H as u32 {
        for x in 0..W as u32 {
            let i = ((y * W as u32 + x) * 4) as usize;
            assert_eq!(r.pixels[i..i + 4], resolved_rgba(x, y), "{name}: colour at ({x}, {y})");
        }
    }
}

/// The 8-sample rows: no format reports 8 (GL_MAX_SAMPLES is 4), so dEQP's
/// checkSampleCount makes them NotSupported before any storage; the
/// storage itself would be GL_INVALID_OPERATION (ES 3.0.6 4.4.2.1).
#[test]
fn eight_samples_is_not_reported() {
    let _g = rig();
    for (name, f) in COLOURS.iter().map(|c| (c.0, c.1.f)).chain(DS.iter().copied()) {
        let mut n: GLint = -1;
        let mut v = [-1; 4];
        // SAFETY: one GLint, then room for four.
        unsafe {
            glGetInternalformativ(GL_RENDERBUFFER, f, GL_NUM_SAMPLE_COUNTS, 1, &mut n);
            glGetInternalformativ(GL_RENDERBUFFER, f, GL_SAMPLES, 4, v.as_mut_ptr());
        }
        assert_eq!(err(), GL_NO_ERROR, "{name}");
        assert_eq!((n, v[0]), (1, 4), "{name}: the one count 4");
        let (rb, e, _) = storage(8, f);
        assert_eq!(e, GL_INVALID_OPERATION, "{name}: 8 samples");
        // SAFETY: a name storage made.
        unsafe { glDeleteRenderbuffers(1, &rb) };
    }
}

macro_rules! colour_rows {
    ($($name:ident),*) => {$(
        mod $name {
            #[test]
            fn samples_2() { super::colour_case(stringify!($name), 2); }
            #[test]
            fn samples_4() { super::colour_case(stringify!($name), 4); }
        }
    )*};
}

macro_rules! ds_rows {
    ($($name:ident),*) => {$(
        mod $name {
            #[test]
            fn samples_2() { super::ds_case(stringify!($name), 2); }
            #[test]
            fn samples_4() { super::ds_case(stringify!($name), 4); }
        }
    )*};
}

colour_rows!(rgba8, srgb8_alpha8, rgb10_a2, rgba4, rgb5_a1, rgb8, rgb565, rg8, r8);
ds_rows!(depth_component32f, depth_component24, depth_component16, depth32f_stencil8, depth24_stencil8, stencil_index8);
