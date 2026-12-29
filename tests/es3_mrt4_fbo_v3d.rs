// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES3 fbo rows' four-colour-attachment shapes on the V3D host
//! back end (plan #505, RC14, item rc14-fbo-test), with the GL core told to
//! offer four draw buffers (`v3d_debug_set_draw_targets(4)`, the knob).
//!
//! The rig is tests/es3_mrt4_readbuf_v3d.rs': the real GL core and V3D back
//! end, a stand-in GPU that applies each job's clear words to each render
//! target's own store. Nothing is drawn. What the sibling tests do not hold:
//!
//! * completeness of a framebuffer with attachments 0..3 in mixed formats
//!   (RGBA8, RGB8, R8, RGBA16F);
//! * GL_COLOR_ATTACHMENT4 as an attachment point (GL_INVALID_OPERATION
//!   or GL_INVALID_ENUM, either refuses it);
//! * glDrawBuffers lists with GL_NONE at 1 and 3 followed by glClearBufferfv
//!   and glClear: only the enabled targets change;
//! * glClearBufferfv of each of the four targets in a mixed-format
//!   framebuffer;
//! * glReadBuffer(attachment 3) with glBlitFramebuffer into a single
//!   attachment framebuffer.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_mrt4_fbo_v3d
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs
#![cfg(all(
    feature = "host-test",
    feature = "gpu-v3d",
    feature = "shaderc-online",
    not(feature = "report-es2"),
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64"),
    feature = "test-knobs"
))]
#![allow(dead_code)]

use core::ffi::{c_char, c_int, c_void, CStr};
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Mutex, OnceLock};

use yakogl::v3d::backend::{v3d_debug_set_job_hook, V3dDebugJobEvent};
use yakogl::v3d::ffi::*;

/* ---- the real layout and packers, built from driver/src/v3d/v3d_tex.c ------ */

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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("es3_readback_v3d");
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let so = dir.join(format!("v3d_tex-{}.so", std::process::id()));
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

mod gl_rig {
    #![allow(clippy::too_many_arguments)]
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::{MutexGuard, Once};
    use yakogl::gl::consts::*;
    use yakogl::gl::context::{self, GlContext};
    use yakogl::gl::es3::*;
    use yakogl::gl::framebuffer::*;
    use yakogl::gl::state::*;
    use yakogl::gl::types::*;
    use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps, OsalV3dCpuOf};
    use yakogl::v3d::backend::*;
    use yakogl::v3d::kick::V3dKick;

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

    /* The signatures are src/v3d/ffi.rs's. Kept as written: a macro call wider
     * than the width is wrapped by some rustfmt releases and left by others, so
     * the gate's `cargo fmt --check` must not depend on the host's release. */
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
        // SAFETY: the library's call, passed on.
        unsafe { f(out, s) }
    }

    /* ---- the job builder, stood in for (driver/src/v3d/v3d_job.c) -------------- */

    #[derive(Clone, Debug)]
    struct SeenJob {
        target: V3dJobTarget,
        clear: Option<V3dJobClear>,
        draws: u32,
    }

    static JOBS: Mutex<Vec<SeenJob>> = Mutex::new(Vec::new());

    fn jobs() -> MutexGuard<'static, Vec<SeenJob>> {
        JOBS.lock().unwrap_or_else(|e| e.into_inner())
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
        jobs().push(SeenJob { target: t, clear: None, draws: 0 });
        t.width != 0 && t.height != 0
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, _d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
        // SAFETY: the backend passes its live job.
        let j = unsafe { &mut *j };
        j.draws += 1;
        // SAFETY: the job's BCL is live.
        unsafe { (*j.bcl).used += 120 };
        if let Some(job) = jobs().last_mut() {
            job.draws += 1;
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
        // SAFETY: the backend passes its live job and clear.
        let (j, c) = unsafe { (&mut *j, *c) };
        // SAFETY: the job's lists are live.
        unsafe {
            (*j.bcl).used += 1;
            (*j.rcl).used = 200;
        }
        if let Some(job) = jobs().last_mut() {
            job.clear = Some(c);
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

    /* ---- the platform ------------------------------------------------------------ */

    /// GPU addresses are 32-bit (the V3D's MMU), from here up.
    const GPU_BASE: u64 = 0x0100_0000;

    struct Alloc {
        /// u64 backing: every u32 view of it is aligned.
        mem: Box<[u64]>,
        size: usize,
    }

    #[derive(Default)]
    struct Platform {
        next: u64,
        allocs: BTreeMap<u64, Alloc>,
        kicks: Vec<V3dKick>,
        log: Vec<String>,
    }

    static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

    fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
        let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(Platform::default))
    }

    /// The CPU view of `n` bytes at GPU address `gpu`.
    fn platform_cpu(p: &mut Platform, gpu: u64, n: usize) -> *mut u8 {
        let (base, a) = p.allocs.range_mut(..=gpu).next_back().expect("an allocation below the address");
        let off = (gpu - base) as usize;
        assert!(off + n <= a.size, "0x{gpu:x}+{n} is past its allocation");
        // SAFETY: inside the allocation.
        unsafe { (a.mem.as_mut_ptr() as *mut u8).add(off) }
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

    /// The texel the tile buffer stores for a render target of output format
    /// `fmt` cleared with the words `w` (`state::clear_words`): the float rows
    /// and the integer rows, as many bytes as the texel has. Empty for a
    /// format the stand-in does not model.
    fn clear_texel(fmt: u32, w: [u32; 4]) -> Vec<u8> {
        let words = |n: usize| -> Vec<u8> { w[..n].iter().flat_map(|x| x.to_le_bytes()).collect() };
        match fmt {
            V3D_OUTPUT_IMAGE_FORMAT_RGBA16F => words(2),
            V3D_OUTPUT_IMAGE_FORMAT_R16F => words(1)[..2].to_vec(),
            V3D_OUTPUT_IMAGE_FORMAT_R32F => words(1),
            V3D_OUTPUT_IMAGE_FORMAT_R8I | V3D_OUTPUT_IMAGE_FORMAT_R8UI => words(1)[..1].to_vec(),
            V3D_OUTPUT_IMAGE_FORMAT_RG8I | V3D_OUTPUT_IMAGE_FORMAT_RG8UI => words(1)[..2].to_vec(),
            V3D_OUTPUT_IMAGE_FORMAT_RGBA8I | V3D_OUTPUT_IMAGE_FORMAT_RGBA8UI => words(1),
            V3D_OUTPUT_IMAGE_FORMAT_R16I | V3D_OUTPUT_IMAGE_FORMAT_R16UI => words(1)[..2].to_vec(),
            V3D_OUTPUT_IMAGE_FORMAT_RG16I | V3D_OUTPUT_IMAGE_FORMAT_RG16UI => words(1),
            V3D_OUTPUT_IMAGE_FORMAT_RGBA16I | V3D_OUTPUT_IMAGE_FORMAT_RGBA16UI => words(2),
            V3D_OUTPUT_IMAGE_FORMAT_R32I | V3D_OUTPUT_IMAGE_FORMAT_R32UI => words(1),
            V3D_OUTPUT_IMAGE_FORMAT_RG32I | V3D_OUTPUT_IMAGE_FORMAT_RG32UI => words(2),
            V3D_OUTPUT_IMAGE_FORMAT_RGBA32I | V3D_OUTPUT_IMAGE_FORMAT_RGBA32UI => words(4),
            V3D_OUTPUT_IMAGE_FORMAT_RGB10_A2UI => {
                /* 16UI in the tile buffer, packed to 10/10/10/2 at the store */
                let (r, g, b, a) = (w[0] & 0x3ff, w[0] >> 16 & 0x3ff, w[1] & 0x3ff, w[1] >> 16 & 3);
                (r | g << 10 | b << 20 | a << 30).to_le_bytes().to_vec()
            }
            V3D_OUTPUT_IMAGE_FORMAT_RGBA8 => words(1),
            _ => Vec::new(),
        }
    }

    /// `texel` into every pixel of a `width` x `height` raster store at
    /// `address`, rows `stride` bytes apart.
    fn fill(address: u32, stride: u32, width: u32, height: u32, texel: &[u8]) {
        if texel.is_empty() || address == 0 {
            return;
        }
        with_platform(|p| {
            let row = (stride as usize).max(width as usize * texel.len());
            let base = platform_cpu(p, u64::from(address), row * height as usize);
            for y in 0..height as usize {
                for x in 0..width as usize {
                    // SAFETY: inside the span platform_cpu checked.
                    unsafe {
                        core::ptr::copy_nonoverlapping(texel.as_ptr(), base.add(y * row + x * texel.len()), texel.len())
                    };
                }
            }
        });
    }

    /// The "GPU": every job completes inside its submit (as src/osal/linux.c),
    /// and a job that clears a colour render target (RT 0 or an RT 1..3 of a
    /// several-attachment job) leaves the clear's texel in every pixel of that
    /// target's raster store: the ES 2.0 job's `rgba8` word, a typed job's
    /// `clear_rt[n]` words packed by the output format the target names.
    /// Nothing else runs: a clear quad (a scissored or masked clear) is a
    /// draw, and draws leave memory alone.
    unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
        if len != size_of::<V3dKick>() {
            return -22;
        }
        // SAFETY: the backend's live descriptor of that size.
        let k = unsafe { *(kick as *const V3dKick) };
        let fence = with_platform(|p| {
            p.kicks.push(k);
            p.kicks.len()
        });
        let job = jobs().get(fence - 1).cloned().expect("the job this kick runs was begun and ended");
        let (t, c) = (job.target, job.clear.expect("the job was ended"));
        if !t.typed && !t.rgb565 && !c.load_rt0 && t.stride as usize >= t.width as usize * 4 {
            /* the ES 2.0 job: RGBA8 words of `rgba8` */
            fill(t.address, t.stride, t.width, t.height, &c.rgba8.to_le_bytes());
        }
        if !t.typed && !t.rgb565 {
            /* the ES 2.0 job's RTs 1..3: RGBA8 words of `rgba8_rt` (RGBA8 targets only) */
            for n in 1..t.rts.min(4) as usize {
                let rt = t.rt[n - 1];
                if !c.load_rt[n - 1] && rt.address != 0 {
                    fill(rt.address, rt.stride, t.width, t.height, &c.rgba8_rt[n - 1].to_le_bytes());
                }
            }
        }
        if t.typed {
            if !c.load_rt0 {
                fill(t.address, t.stride, t.width, t.height, &clear_texel(t.rt_format[0], c.clear_rt[0]));
            }
            for n in 1..t.rts.min(4) as usize {
                if !c.load_rt[n - 1] {
                    let rt = t.rt[n - 1];
                    fill(rt.address, rt.stride, t.width, t.height, &clear_texel(t.rt_format[n], c.clear_rt[n]));
                }
            }
        }
        fence as i64
    }

    unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
        0
    }

    unsafe extern "C" fn p_completed() -> i64 {
        with_platform(|p| p.kicks.len() as i64)
    }

    unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
        use yakogl::osal::{
            OSAL_QUERY_V3D_BIN_POOL, OSAL_QUERY_V3D_CPU_OF_GPU, OSAL_QUERY_V3D_JOB_OPEN, OSAL_QUERY_V3D_VPM_BYTES,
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
        if what == OSAL_QUERY_V3D_JOB_OPEN && out_sz == 4 {
            return 0;
        }
        if what == OSAL_QUERY_V3D_BIN_POOL {
            return -61; /* ENODATA, as zephyr_v3d.c answers before the first job */
        }
        -22 /* no TFU, the default budgets, no clock */
    }

    /// The library logs every line as `log("%s", line)` (`osal::log_str`), so a
    /// two-pointer function takes it; on x86-64 and AArch64 Linux a variadic call
    /// passes those two arguments as a plain one does.
    unsafe extern "C" fn p_log2(_fmt: *const c_char, line: *const c_char) {
        // SAFETY: the library passes a NUL-terminated line.
        let s = unsafe { CStr::from_ptr(line) }.to_string_lossy().into_owned();
        with_platform(|p| p.log.push(s));
    }

    type LogFn = unsafe extern "C" fn(*const c_char, ...);

    unsafe extern "C" fn p_init(_platform_arg: *mut c_void) -> i32 {
        0
    }

    /// The platform's table (made once, at run time: the log hook is a cast).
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

    /* ---- the context ------------------------------------------------------------- */

    const CANVAS: (i32, i32) = (16, 16);

    static LOCK: Mutex<()> = Mutex::new(());
    static ONCE: Once = Once::new();
    static mut CTX: *mut GlContext = core::ptr::null_mut();

    /// One job as the back end's job hook told it.
    #[derive(Clone, Debug)]
    pub struct HookJob {
        pub target: V3dJobTarget,
        pub no_alpha_rt: [bool; 3],
        pub draws: Vec<V3dJobState>,
        pub clear: Option<V3dJobClear>,
    }

    static HOOKED: Mutex<Vec<HookJob>> = Mutex::new(Vec::new());

    fn job_hook(e: &V3dDebugJobEvent) {
        let mut h = HOOKED.lock().unwrap_or_else(|e| e.into_inner());
        match *e {
            V3dDebugJobEvent::Begin { target, no_alpha_rt } => {
                h.push(HookJob { target, no_alpha_rt, draws: Vec::new(), clear: None })
            }
            V3dDebugJobEvent::Draw { state } => h.last_mut().expect("a draw inside a begun job").draws.push(state),
            V3dDebugJobEvent::End { clear } => h.last_mut().expect("an end of a begun job").clear = Some(clear),
        }
    }

    /// The jobs the hook saw since the last call (flushing first).
    pub fn hooked_jobs() -> Vec<HookJob> {
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        core::mem::take(&mut *HOOKED.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// The one context and backend of the file, set up once; the tests take
    /// turns, each starting with a clean error state and an empty log.
    pub fn rig() -> MutexGuard<'static, ()> {
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        ONCE.call_once(|| {
            v3d_debug_set_job_hook(Some(job_hook));
            // SAFETY: statics; the lock serialises every GL call of the file.
            unsafe {
                osal_set_ops(osal());
                yakogl::backend::g_backend = &yakogl_backend_v3d;
                assert_eq!(yakogl::backend::init(), 0, "{:?}", logs());
                CTX = context::gl_context_create(CANVAS.0 as u32, CANVAS.1 as u32);
                assert!(!CTX.is_null(), "{:?}", logs());
            }
        });
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glFinish();
            while glGetError() != GL_NO_ERROR {}
        }
        with_platform(|p| p.log.clear());
        HOOKED.lock().unwrap_or_else(|e| e.into_inner()).clear();
        yakogl::v3d::debug::v3d_debug_set_draw_targets(4);
        g
    }

    pub fn logs() -> Vec<String> {
        with_platform(|p| p.log.clone())
    }

    pub fn err() -> GLenum {
        // SAFETY: a plain GL call.
        unsafe { glGetError() }
    }

    /* ---- framebuffers and reads ------------------------------------------------ */

    pub const W: GLsizei = 8;
    pub const H: GLsizei = 4;
    pub const RGBA8: GLenum = GL_RGBA8;

    /// A complete framebuffer of one W x H renderbuffer per format on colour
    /// attachments 0.., bound, every attachment a draw buffer. Dropped: the
    /// names go.
    pub struct Fb {
        pub fbo: GLuint,
        pub rbs: Vec<GLuint>,
    }

    impl Fb {
        pub fn new(formats: &[GLenum]) -> Fb {
            let mut fbo = 0;
            let mut rbs = Vec::new();
            // SAFETY: plain GL calls with room for one name each.
            unsafe {
                glGenFramebuffers(1, &mut fbo);
                glBindFramebuffer(GL_FRAMEBUFFER, fbo);
                for (n, f) in formats.iter().enumerate() {
                    let mut rb = 0;
                    glGenRenderbuffers(1, &mut rb);
                    glBindRenderbuffer(GL_RENDERBUFFER, rb);
                    glRenderbufferStorage(GL_RENDERBUFFER, *f, W, H);
                    assert_eq!(glGetError(), GL_NO_ERROR, "renderbuffer storage {f:#x}");
                    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0 + n as u32, GL_RENDERBUFFER, rb);
                    rbs.push(rb);
                }
                assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
                assert_eq!(
                    glCheckFramebufferStatus(GL_FRAMEBUFFER),
                    GL_FRAMEBUFFER_COMPLETE,
                    "{formats:x?}: {:?}",
                    logs()
                );
                let bufs: Vec<GLenum> = (0..formats.len() as u32).map(|n| GL_COLOR_ATTACHMENT0 + n).collect();
                glDrawBuffers(bufs.len() as GLsizei, bufs.as_ptr());
                glViewport(0, 0, W, H);
                glDisable(GL_SCISSOR_TEST);
                glColorMask(1, 1, 1, 1);
            }
            Fb { fbo, rbs }
        }
    }

    impl Drop for Fb {
        fn drop(&mut self) {
            // SAFETY: names this framebuffer made.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &self.fbo);
                glDeleteRenderbuffers(self.rbs.len() as GLsizei, self.rbs.as_ptr());
            }
        }
    }

    /// The clear colour of RGBA8 attachment `n`: none equals another.
    pub fn colour(n: usize) -> [f32; 4] {
        [(n as f32 + 1.0) * 0.2, 1.0 - n as f32 * 0.25, 0.5, 1.0]
    }

    /// The bytes RGBA / UNSIGNED_BYTE gives for `colour(n)`.
    pub fn bytes(n: usize) -> [u8; 4] {
        colour(n).map(|v| (v * 255.0 + 0.5) as u8)
    }

    /// glClearBufferfv of each of four RGBA8 attachments to its own `colour`.
    pub fn clear_four() {
        for n in 0..4 {
            // SAFETY: a four-element array.
            unsafe { glClearBufferfv(GL_COLOR, n as GLint, colour(n).as_ptr()) };
        }
    }

    /// The whole W x H read buffer as RGBA / UNSIGNED_BYTE: the error and the
    /// bytes (0xee where a refused read wrote nothing).
    pub fn read_bytes() -> (GLenum, Vec<u8>) {
        let mut out = vec![0xeeu8; (W * H) as usize * 4];
        // SAFETY: room for W x H pixels of 4 bytes.
        unsafe {
            while glGetError() != GL_NO_ERROR {}
            glReadPixels(0, 0, W, H, GL_RGBA, GL_UNSIGNED_BYTE, out.as_mut_ptr() as *mut c_void);
            (glGetError(), out)
        }
    }

    /// The same for the integer pair (RGBA_INTEGER with `ty`).
    pub fn read_words(ty: GLenum) -> (GLenum, Vec<u32>) {
        let mut out = vec![0xdead_beefu32; (W * H) as usize * 4];
        // SAFETY: room for W x H pixels of 16 bytes.
        unsafe {
            while glGetError() != GL_NO_ERROR {}
            glReadPixels(0, 0, W, H, GL_RGBA_INTEGER, ty, out.as_mut_ptr() as *mut c_void);
            (glGetError(), out)
        }
    }

    /// Every 4-byte pixel of `px` is `want`.
    pub fn all_pixels(px: &[u8], want: [u8; 4]) -> bool {
        px.chunks(4).all(|p| p == want)
    }
}

use gl_rig::*;
use yakogl::gl::consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;

const RGB8: GLenum = GL_RGB8;
const R8: GLenum = GL_R8;
const RGBA16F: GLenum = GL_RGBA16F;

fn att(n: u32) -> GLenum {
    GL_COLOR_ATTACHMENT0 + n
}

fn read_att(n: u32) {
    // SAFETY: a plain GL call.
    unsafe { glReadBuffer(att(n)) };
    assert_eq!(err(), GL_NO_ERROR, "glReadBuffer({n}): {:?}", logs());
}

fn draw_buffers(list: &[GLenum]) {
    // SAFETY: `list` outlives the call.
    unsafe { glDrawBuffers(list.len() as GLsizei, list.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "glDrawBuffers {list:x?}: {:?}", logs());
}

#[test]
fn four_attachments_of_mixed_formats_are_complete() {
    let _g = rig();
    // Fb::new asserts GL_FRAMEBUFFER_COMPLETE.
    for formats in
        [[RGBA8, RGB8, R8, RGBA16F], [RGBA16F, R8, RGB8, RGBA8], [R8, R8, R8, R8], [RGB8, RGBA8, RGBA16F, R8]]
    {
        let _fb = Fb::new(&formats);
        assert_eq!(err(), GL_NO_ERROR, "{formats:x?}");
    }
}

/// COLOR_ATTACHMENTm with m >= MAX_COLOR_ATTACHMENTS (4) is refused:
/// GL_INVALID_OPERATION or GL_INVALID_ENUM (the GL core answers
/// GL_INVALID_ENUM today). The framebuffer keeps its four attachments.
#[test]
fn color_attachment_4_is_refused() {
    let _g = rig();
    let fb = Fb::new(&[RGBA8; 4]);
    let mut max = 0;
    let mut rb = 0;
    // SAFETY: plain GL calls with room for one name / int each.
    unsafe {
        glGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &mut max);
        assert_eq!(max, 4);
        glGenRenderbuffers(1, &mut rb);
        glBindRenderbuffer(GL_RENDERBUFFER, rb);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, W, H);
        assert_eq!(glGetError(), GL_NO_ERROR);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, att(4), GL_RENDERBUFFER, rb);
        let e = glGetError();
        assert!(e == GL_INVALID_OPERATION || e == GL_INVALID_ENUM, "attachment 4 gave {e:#x}");
        let mut ty = 0;
        glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, att(3), GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE, &mut ty);
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(ty as GLenum, GL_RENDERBUFFER, "attachment 3 is still there");
        glGetFramebufferAttachmentParameteriv(GL_FRAMEBUFFER, att(4), GL_FRAMEBUFFER_ATTACHMENT_OBJECT_TYPE, &mut ty);
        let e = glGetError();
        assert!(e == GL_INVALID_OPERATION || e == GL_INVALID_ENUM, "query of attachment 4 gave {e:#x}");
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteRenderbuffers(1, &rb);
    }
    drop(fb);
}

/// A list naming attachment 4, or five entries, is refused and the list stays.
#[test]
fn draw_buffers_past_four_are_refused() {
    let _g = rig();
    let _fb = Fb::new(&[RGBA8; 4]);
    let five = [att(0), att(1), att(2), att(3), att(4)];
    // SAFETY: plain GL calls; the lists outlive them.
    unsafe {
        glDrawBuffers(5, five.as_ptr());
        assert_eq!(glGetError(), GL_INVALID_VALUE, "five entries");
        glDrawBuffers(4, [att(0), att(1), att(2), att(4)].as_ptr());
        assert_eq!(glGetError(), GL_INVALID_OPERATION, "attachment 4 in the list");
        let mut v = 0;
        glGetIntegerv(GL_DRAW_BUFFER3, &mut v);
        assert_eq!(glGetError(), GL_NO_ERROR);
        assert_eq!(v as GLenum, att(3), "the refused lists changed nothing");
    }
}

fn px_at(n: u32) -> Vec<u8> {
    read_att(n);
    let (e, p) = read_bytes();
    assert_eq!(e, GL_NO_ERROR, "read {n}: {:?}", logs());
    p
}

/// GL_NONE at 1 and 3: glClear writes attachments 0 and 2 only, and
/// glClearBufferfv of the GL_NONE draw buffers clears nothing.
#[test]
fn gaps_at_1_and_3_clear_only_the_enabled_targets() {
    let _g = rig();
    let _fb = Fb::new(&[RGBA8; 4]);
    clear_four();
    draw_buffers(&[att(0), GL_NONE, att(2), GL_NONE]);
    // SAFETY: plain GL calls; the colours are four-element arrays.
    unsafe {
        glClearColor(0.0, 1.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glClearBufferfv(GL_COLOR, 1, [1.0f32, 0.0, 1.0, 1.0].as_ptr());
        glClearBufferfv(GL_COLOR, 3, [1.0f32, 0.0, 1.0, 1.0].as_ptr());
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
    }
    assert!(all_pixels(&px_at(0), [0, 255, 0, 255]), "attachment 0 cleared");
    assert!(all_pixels(&px_at(1), bytes(1)), "attachment 1 (GL_NONE) kept");
    assert!(all_pixels(&px_at(2), [0, 255, 0, 255]), "attachment 2 cleared");
    assert!(all_pixels(&px_at(3), bytes(3)), "attachment 3 (GL_NONE) kept");
    // the gaps filled: attachments 1 and 3 only
    draw_buffers(&[GL_NONE, att(1), GL_NONE, att(3)]);
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.0, 0.0, 1.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert!(all_pixels(&px_at(0), [0, 255, 0, 255]), "attachment 0 kept");
    assert!(all_pixels(&px_at(1), [0, 0, 255, 255]), "attachment 1 cleared");
    assert!(all_pixels(&px_at(2), [0, 255, 0, 255]), "attachment 2 kept");
    assert!(all_pixels(&px_at(3), [0, 0, 255, 255]), "attachment 3 cleared");
}

/// glClearBufferfv of draw buffers 0..3 of an RGBA8 framebuffer, each its
/// own colour, in an order that is not the attachment order.
#[test]
fn clearbufferfv_of_each_of_four_targets() {
    let _g = rig();
    let _fb = Fb::new(&[RGBA8; 4]);
    for n in [3usize, 1, 0, 2] {
        // SAFETY: a four-element array.
        unsafe { glClearBufferfv(GL_COLOR, n as GLint, colour(n).as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR, "clear {n}: {:?}", logs());
    }
    for n in 0..4 {
        assert!(all_pixels(&px_at(n as u32), bytes(n)), "attachment {n}");
    }
}

/// glClearBufferfv in a mixed RGBA8 / RGB8 / R8 / RGBA16F framebuffer: the
/// RGBA8 and RGBA16F targets read back their colours, the others clear
/// without an error.
#[test]
fn clearbufferfv_in_a_mixed_format_framebuffer() {
    let _g = rig();
    let _fb = Fb::new(&[RGBA8, RGB8, R8, RGBA16F]);
    for n in 0..4 {
        // SAFETY: a four-element array.
        unsafe { glClearBufferfv(GL_COLOR, n, colour(n as usize).as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR, "clear {n}: {:?}", logs());
    }
    assert!(all_pixels(&px_at(0), bytes(0)), "RGBA8 at 0");
    let c = colour(3);
    read_att(3);
    let mut f = vec![-1.0f32; (W * H) as usize * 4];
    // SAFETY: room for W x H float pixels.
    unsafe { glReadPixels(0, 0, W, H, GL_RGBA, GL_FLOAT, f.as_mut_ptr() as *mut c_void) };
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    for p in f.chunks(4) {
        for k in 0..4 {
            assert!((p[k] - c[k]).abs() < 1e-3, "RGBA16F at 3: {p:?} want {c:?}");
        }
    }
}

/// glReadBuffer(attachment 3) and glBlitFramebuffer into a one-attachment
/// framebuffer: the destination takes attachment 3, not 0.
#[test]
fn blit_of_read_buffer_3_reaches_a_single_attachment() {
    let _g = rig();
    let src = Fb::new(&[RGBA8; 4]);
    clear_four();
    let dst = Fb::new(&[RGBA8]);
    // SAFETY: a four-element array; plain GL calls.
    unsafe {
        glClearBufferfv(GL_COLOR, 0, [0.0f32, 0.0, 0.0, 1.0].as_ptr());
        glBindFramebuffer(GL_READ_FRAMEBUFFER, src.fbo);
        glBindFramebuffer(GL_DRAW_FRAMEBUFFER, dst.fbo);
    }
    read_att(3);
    // SAFETY: plain GL calls.
    unsafe {
        glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, GL_COLOR_BUFFER_BIT, GL_NEAREST);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindFramebuffer(GL_READ_FRAMEBUFFER, dst.fbo);
    }
    read_att(0);
    let (e, p) = read_bytes();
    assert_eq!(e, GL_NO_ERROR);
    assert!(all_pixels(&p, bytes(3)), "attachment 3's colour reached the single target");
}

/// The RGBA / UNSIGNED_BYTE read-back of `n` after the clear colour `c` on a
/// target of `fmt`: an alpha-less target reads alpha 1, R8 reads 0 in G and B.
fn expect_px(fmt: GLenum, c: [f32; 4]) -> [u8; 4] {
    let b = c.map(|v| (v * 255.0 + 0.5) as u8);
    match fmt {
        GL_RGB8 => [b[0], b[1], b[2], 255],
        GL_R8 => [b[0], 0, 0, 255],
        _ => b,
    }
}

fn clear_all_mixed(c: [f32; 4]) {
    for n in 0..4 {
        // SAFETY: a four-element array.
        unsafe { glClearBufferfv(GL_COLOR, n, c.as_ptr()) };
        assert_eq!(err(), GL_NO_ERROR, "clear {n}: {:?}", logs());
    }
}

/// A full glClearBufferfv: the RGB8 and R8 targets read back their colour
/// with alpha 1 (rgb-load-fix, rgb-mask-fix).
#[test]
fn rgb8_and_r8_read_back_after_a_full_clear() {
    let _g = rig();
    for formats in [[RGBA8, RGB8, R8, RGBA8], [RGBA8, R8, RGB8, RGB8], [RGB8, RGBA8, R8, R8]] {
        let _fb = Fb::new(&formats);
        // alpha 0.25 in the clear colour: an alpha-less target must not show it
        let c = [0.8, 0.4, 0.6, 0.25];
        clear_all_mixed(c);
        for (n, f) in formats.iter().enumerate() {
            assert!(all_pixels(&px_at(n as u32), expect_px(*f, c)), "{formats:x?} attachment {n} ({f:#x})");
        }
    }
}

/// A masked and a scissored clear of the RGB8 and R8 targets are accepted.
/// Their read-back is NOT checked: such a clear is a quad draw, and this
/// rig's `v3d_job_draw` stand-in leaves memory alone (it would have to run
/// the clear shader with the job's scissor and per-RT write masks, which the
/// rig cannot do without a model of the QPU code). The alpha-1 rule for those
/// draws is covered by the rgb-mask-fix tests of tests/es3_mrt4_rgb_v3d.rs.
#[test]
fn rgb8_and_r8_masked_and_scissored_clears_are_accepted() {
    let _g = rig();
    let formats = [RGBA8, RGB8, R8, RGB8];
    let _fb = Fb::new(&formats);
    clear_all_mixed([0.2, 0.4, 0.6, 0.8]);
    // SAFETY: plain GL calls.
    unsafe {
        glColorMask(0, 1, 0, 0);
        glClearColor(1.0, 1.0, 1.0, 0.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glColorMask(1, 1, 1, 1);
        assert_eq!(glGetError(), GL_NO_ERROR, "masked: {:?}", logs());
        glEnable(GL_SCISSOR_TEST);
        glScissor(0, 0, W / 2, H);
        glClearColor(0.9, 0.1, 0.3, 0.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glDisable(GL_SCISSOR_TEST);
        assert_eq!(glGetError(), GL_NO_ERROR, "scissored: {:?}", logs());
    }
    for n in 0..4 {
        let (e, _) = {
            read_att(n);
            read_bytes()
        };
        assert_eq!(e, GL_NO_ERROR, "read {n}: {:?}", logs());
    }
}

/* ---- the job hook: masked and scissored clears over RGBA8, RGB8, RG8, R8 ---- */

const MIXED: [GLenum; 4] = [RGBA8, RGB8, GL_RG8, R8];
/// Each target's channels (R=1, G=2, B=4, A=8) in `MIXED`.
const CHANNELS: [u32; 4] = [0xf, 0x7, 0x3, 0x1];

/// RT `rt`'s COLOR_WRITE_MASKS nibble of a draw (set = written).
fn rt_mask(st: &V3dJobState, rt: usize) -> u32 {
    if rt > 0 && st.rt_colormask_own {
        (st.rt_colormask >> (4 * (rt - 1))) & 0xf
    } else {
        st.colormask & 0xf
    }
}

/// RT `rt`'s clear word of a job (RGBA8 words; a typed job's word 0).
fn clear_word(t: &V3dJobTarget, c: &V3dJobClear, rt: usize) -> u32 {
    match (t.typed, rt) {
        (true, n) => c.clear_rt[n][0],
        (false, 0) => c.rgba8,
        (false, n) => c.rgba8_rt[n - 1],
    }
}

/// A scissored clear under glColorMask(`m`) over RGBA8, RGB8, RG8 and R8 is
/// one job with one quad: the GL's box, each target's mask the GL's mask
/// limited to that format's channels, all four loaded (nothing TLB-cleared)
/// and `no_alpha_rt` marks RT 1..3 (RGB8, RG8, R8), none of which has alpha.
#[test]
fn masked_scissored_clear_limits_each_rts_mask_to_its_format() {
    let _g = rig();
    for m in [[1u8, 1, 1, 1], [1, 1, 0, 1], [1, 0, 1, 1], [0, 1, 1, 1]] {
        let _fb = Fb::new(&MIXED);
        clear_all_mixed([0.1, 0.2, 0.3, 0.4]);
        let _ = hooked_jobs();
        // SAFETY: plain GL calls.
        unsafe {
            glEnable(GL_SCISSOR_TEST);
            glScissor(2, 1, 3, 2);
            glColorMask(m[0], m[1], m[2], m[3]);
            glClearColor(0.9, 0.8, 0.7, 0.6);
            glClear(GL_COLOR_BUFFER_BIT);
            glColorMask(1, 1, 1, 1);
            glDisable(GL_SCISSOR_TEST);
        }
        assert_eq!(err(), GL_NO_ERROR, "{m:?}: {:?}", logs());
        let jobs = hooked_jobs();
        assert_eq!(jobs.len(), 1, "{m:?}: one job: {jobs:?}");
        let j = &jobs[0];
        assert_eq!(j.no_alpha_rt, [true; 3], "{m:?}: RGB8, RG8 and R8 have no alpha");
        assert_eq!(j.draws.len(), 1, "{m:?}: one clear quad");
        let st = &j.draws[0];
        assert!(st.scissor, "{m:?}: scissor test on");
        assert_eq!(
            [st.scissor_minx, st.scissor_miny, st.scissor_maxx, st.scissor_maxy],
            [2, 1, 5, 3],
            "{m:?}: the GL's box"
        );
        let gl_mask = (m[0] as u32) | (m[1] as u32) << 1 | (m[2] as u32) << 2 | (m[3] as u32) << 3;
        for (rt, &chan) in CHANNELS.iter().enumerate() {
            assert_eq!(rt_mask(st, rt), gl_mask & chan, "{m:?}: RT {rt}'s write mask");
        }
        let c = j.clear.as_ref().expect("the job ended");
        assert!(c.load_rt0 && c.load_rt.iter().all(|&l| l), "{m:?}: all four loaded, none TLB-cleared");
        assert_eq!(c.force_alpha_1_rt, [true; 3], "{m:?}: the alpha-less loads are forced");
    }
}

/// An unmasked full glClear (no scissor) over the same four targets is the
/// TLB's clear alone: one job, no draw, nothing loaded, each target's clear
/// word the GL's colour in the target's own channels, the alpha-less
/// targets marked and forced.
#[test]
fn unmasked_full_clear_is_a_tlb_clear_with_the_gl_colour() {
    let _g = rig();
    let _fb = Fb::new(&MIXED);
    let _ = hooked_jobs();
    // SAFETY: plain GL calls.
    unsafe {
        glClearColor(0.2, 0.4, 0.6, 0.8);
        glClear(GL_COLOR_BUFFER_BIT);
    }
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    let jobs = hooked_jobs();
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    let j = &jobs[0];
    assert!(j.draws.is_empty(), "no quad: {:?}", j.draws);
    assert_eq!(j.no_alpha_rt, [true; 3]);
    let c = j.clear.as_ref().expect("the job ended");
    assert!(!c.load_rt0 && c.load_rt.iter().all(|&l| !l), "nothing loaded: the TLB clears");
    assert_eq!(c.force_alpha_1_rt, [true; 3]);
    let b = [0.2f32, 0.4, 0.6, 0.8].map(|v| (v * 255.0 + 0.5) as u32);
    for (rt, &ch) in CHANNELS.iter().enumerate() {
        let w = clear_word(&j.target, c, rt);
        // the word's bytes: R in the low byte; only the target's channels count
        for (i, &want) in b.iter().enumerate() {
            if ch >> i & 1 == 1 {
                assert_eq!((w >> (8 * i)) & 0xff, want, "RT {rt}: channel {i} of the clear word {w:#x}");
            }
        }
    }
}
