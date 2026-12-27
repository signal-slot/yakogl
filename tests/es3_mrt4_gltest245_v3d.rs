// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A host replay of gl_test case 245 `mrt4` (driver/tools/pvrlab/gl_test_es3_mrt4.inc,
//! docs/notes/mrt4-v3d-pvr.md section 4.1) on the V3D back end with four draw
//! targets (`v3d_debug_set_draw_targets(4)`, the board's knob), plan #505 item
//! gltest245-host-replay. One `#[test]` per part of the case, with the case's
//! GL call sequence and its 64x64 texture attachments:
//!
//! - setup: the limits answer 4, four RGBA8 textures are COMPLETE, the four
//!   draw buffers are accepted, no GL error;
//! - part 1: glClearBufferfv of draw buffers 0..3, each with its own colour;
//! - part 2: one quad of the four-output shader: no refusal, four render
//!   targets with their own addresses, every write mask open;
//! - part 3: glDrawBuffers({ATT0, NONE, ATT2, ATT3}) and the quad: RT 1's
//!   write mask is closed, 0, 2 and 3 open;
//! - part 4: the scissored glClearBufferfv of draw buffer 3: one quad over four
//!   loaded targets, the GL's box, every RT 1..3 mask open (clear-rt3-fix);
//! - part 5a / 5b: the 16F+8+8 and 16F+16F+8+8 framebuffers are COMPLETE and
//!   draw without a refusal (5b is V3D's own check: no register budget).
//!
//! The rig is tests/es3_mrt4_clear_v3d.rs': the real V3D back end, the job
//! builder and the GPU stood in for. The stand-in applies a job's TLB clear to
//! each render target's store and leaves a draw alone, so the clears of part 1
//! are read back with glReadPixels, while the pixels a draw or a clear quad
//! writes are the board's: for those the test pins the recorded job (target
//! count, loaded targets, the state's masks and box). The case's fail-mask
//! bits that read a drawn pixel (4-7, 8-11, 12-14 and 16-23) cannot be
//! predicted by the host beyond that.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,test-knobs --test es3_mrt4_gltest245_v3d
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
    pub struct SeenJob {
        pub target: V3dJobTarget,
        pub clear: Option<V3dJobClear>,
        pub draws: u32,
        /// The state, fragment colour block and vertex count of each draw (a clear quad).
        pub quads: Vec<(V3dJobState, Vec<u32>, u32)>,
    }

    static JOBS: Mutex<Vec<SeenJob>> = Mutex::new(Vec::new());

    pub fn jobs() -> MutexGuard<'static, Vec<SeenJob>> {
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
        jobs().push(SeenJob { target: t, clear: None, draws: 0, quads: Vec::new() });
        t.width != 0 && t.height != 0
    }

    #[no_mangle]
    unsafe extern "C" fn v3d_job_draw(j: *mut V3dJob, d: *const V3dJobDraw, _layout: *mut c_void) -> i32 {
        // SAFETY: the backend passes its live job.
        let j = unsafe { &mut *j };
        j.draws += 1;
        // SAFETY: the job's BCL is live.
        unsafe { (*j.bcl).used += 120 };
        // SAFETY: a draw whose state and colour block live for the call.
        let (st, words, count) = unsafe {
            let d = &*d;
            let n = d.fs_storage.count as usize;
            let w = if d.fs_storage.words.is_null() || n == 0 {
                Vec::new()
            } else {
                core::slice::from_raw_parts(d.fs_storage.words, n).to_vec()
            };
            (*d.st, w, d.count)
        };
        if let Some(job) = jobs().last_mut() {
            job.draws += 1;
            job.quads.push((st, words, count));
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

    /// The one context and backend of the file, set up once; the tests take
    /// turns, each starting with a clean error state and an empty log.
    pub fn rig() -> MutexGuard<'static, ()> {
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        ONCE.call_once(|| {
            yakogl::v3d::backend::v3d_debug_set_job_hook(Some(super::hook));
            // SAFETY: statics; the lock serialises every GL call of the file.
            unsafe {
                osal_set_ops(osal());
                yakogl::backend::g_backend = &yakogl_backend_v3d;
                yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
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
        super::hooked().clear();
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
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::v3d::ffi::V3dJobState;

/* ---- the job hook: each job's begin, draws and end ------------------------------- */

/// One job as `v3d_debug_set_job_hook` told it.
#[derive(Clone, Debug)]
struct HookJob {
    target: V3dJobTarget,
    no_alpha_rt: [bool; 3],
    draws: Vec<V3dJobState>,
    clear: Option<V3dJobClear>,
}

static HOOKED: Mutex<Vec<HookJob>> = Mutex::new(Vec::new());

fn hooked() -> std::sync::MutexGuard<'static, Vec<HookJob>> {
    HOOKED.lock().unwrap_or_else(|e| e.into_inner())
}

fn hook(e: &yakogl::v3d::backend::V3dDebugJobEvent) {
    use yakogl::v3d::backend::V3dDebugJobEvent as E;
    let mut h = hooked();
    match *e {
        E::Begin { target, no_alpha_rt } => h.push(HookJob { target, no_alpha_rt, draws: Vec::new(), clear: None }),
        E::Draw { state } => h.last_mut().expect("a draw inside a begun job").draws.push(state),
        E::End { clear } => h.last_mut().expect("an end of a begun job").clear = Some(clear),
    }
}

fn hmark() -> usize {
    hooked().len()
}

fn hsince(m: usize) -> Vec<HookJob> {
    hooked()[m..].to_vec()
}

/// RT `rt`'s clear word (the packed RGBA8 of an untyped job).
fn clear_word(t: &V3dJobTarget, c: &V3dJobClear, rt: usize) -> u32 {
    match (t.typed, rt) {
        (true, n) => c.clear_rt[n][0],
        (false, 0) => c.rgba8,
        (false, n) => c.rgba8_rt[n - 1],
    }
}

/// `rgba8` as the job packs a colour: R in the low byte.
fn word(c: [u8; 4]) -> u32 {
    u32::from_le_bytes(c)
}

/// The invariants of every job of this case: four RGBA8 targets have alpha, so
/// no RT is alpha-forced and `no_alpha_rt` is clear.
fn rgba_jobs_have_alpha(js: &[HookJob]) {
    for j in js {
        assert_eq!(j.no_alpha_rt, [false; 3], "RGBA8 targets: no alpha-less RT: {j:?}");
        let c = j.clear.as_ref().expect("an ended job");
        assert!(!c.force_alpha_1 && c.force_alpha_1_rt == [false; 3], "no alpha forcing: {c:?}");
    }
}

/* ---- the case's constants ------------------------------------------------------ */

/// gl_test's TW x TH.
const TS: GLsizei = 64;

const ALL: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];
const GAP: [GLenum; 4] = [GL_COLOR_ATTACHMENT0, GL_NONE, GL_COLOR_ATTACHMENT2, GL_COLOR_ATTACHMENT3];

const CLEAR: [[f32; 4]; 4] = [
    [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0],
    [1.0, 128.0 / 255.0, 128.0 / 255.0, 1.0],
    [128.0 / 255.0, 1.0, 128.0 / 255.0, 1.0],
    [128.0 / 255.0, 128.0 / 255.0, 1.0, 1.0],
];
const CLEAR_WANT: [[u8; 4]; 4] =
    [[128, 128, 128, 255], [255, 128, 128, 255], [128, 255, 128, 255], [128, 128, 255, 255]];

const VS: &str = "#version 300 es\nlayout(location = 0) in vec4 a_pos;\nvoid main()\n{\n    gl_Position = a_pos;\n}\n";
const FS: &str = "#version 300 es\nprecision mediump float;\n\
layout(location = 0) out vec4 o0;\nlayout(location = 1) out vec4 o1;\n\
layout(location = 2) out vec4 o2;\nlayout(location = 3) out vec4 o3;\n\
void main()\n{\n    o0 = vec4(1.0, 0.0, 0.0, 1.0);\n    o1 = vec4(0.0, 1.0, 0.0, 1.0);\n\
    o2 = vec4(0.0, 0.0, 1.0, 1.0);\n    o3 = vec4(1.0, 1.0, 0.0, 1.0);\n}\n";

const QUAD: [[f32; 4]; 6] = [
    [-1.0, -1.0, 0.0, 1.0],
    [1.0, -1.0, 0.0, 1.0],
    [-1.0, 1.0, 0.0, 1.0],
    [1.0, -1.0, 0.0, 1.0],
    [1.0, 1.0, 0.0, 1.0],
    [-1.0, 1.0, 0.0, 1.0],
];

/// The case's framebuffer: `fmt[n]` RGBA16F (true) or RGBA8 texture at
/// attachment n, `count` attachments. Bound; dropped: names go.
struct TexFb {
    fbo: GLuint,
    tex: [GLuint; 4],
}

impl TexFb {
    fn new(fmt: [bool; 4], count: usize) -> TexFb {
        let (mut fbo, mut tex) = (0, [0; 4]);
        // SAFETY: plain GL calls with room for the names.
        unsafe {
            glGenTextures(4, tex.as_mut_ptr());
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            for n in 0..count {
                glBindTexture(GL_TEXTURE_2D, tex[n]);
                if fmt[n] {
                    glTexImage2D(
                        GL_TEXTURE_2D,
                        0,
                        GL_RGBA16F as GLint,
                        TS,
                        TS,
                        0,
                        GL_RGBA,
                        GL_HALF_FLOAT,
                        core::ptr::null(),
                    );
                } else {
                    glTexImage2D(
                        GL_TEXTURE_2D,
                        0,
                        GL_RGBA8 as GLint,
                        TS,
                        TS,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        core::ptr::null(),
                    );
                }
                glFramebufferTexture2D(GL_FRAMEBUFFER, ALL[n], GL_TEXTURE_2D, tex[n], 0);
            }
        }
        TexFb { fbo, tex }
    }

    fn status(&self) -> GLenum {
        // SAFETY: a plain GL call.
        unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }
    }
}

impl Drop for TexFb {
    fn drop(&mut self) {
        // SAFETY: names this framebuffer made.
        unsafe {
            glReadBuffer(GL_COLOR_ATTACHMENT0);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glDeleteFramebuffers(1, &self.fbo);
            glDeleteTextures(4, self.tex.as_ptr());
            glUseProgram(0);
        }
    }
}

fn link() -> GLuint {
    let sh = |ty: GLenum, text: &str| -> GLuint {
        let text = CString::new(text).unwrap();
        // SAFETY: plain GL calls; one NUL-terminated source.
        unsafe {
            let s = glCreateShader(ty);
            let p: [*const c_char; 1] = [text.as_ptr()];
            glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
            glCompileShader(s);
            let mut ok: GLint = 0;
            glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
            assert_eq!(ok, 1, "{text:?} did not compile: {:?}", logs());
            s
        }
    };
    let (v, f) = (sh(GL_VERTEX_SHADER, VS), sh(GL_FRAGMENT_SHADER, FS));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the four-output program links: {:?}", logs());
        p
    }
}

/// The case's setup: program, vertex data, viewport; no blend.
fn setup(prog: GLuint) {
    // SAFETY: QUAD is static and outlives every draw.
    unsafe {
        glUseProgram(prog);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 16, QUAD.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDisable(GL_BLEND);
        glViewport(0, 0, TS, TS);
    }
}

fn clear_each() {
    for (n, clear) in CLEAR.iter().enumerate() {
        // SAFETY: a four-element array.
        unsafe { glClearBufferfv(GL_COLOR, n as GLint, clear.as_ptr()) };
    }
}

fn finish() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
}

fn quad_draw() {
    // SAFETY: a plain GL call; the vertex pointer is static.
    unsafe { glDrawArrays(GL_TRIANGLES, 0, 6) };
    finish();
}

fn px(n: usize, x: GLint, y: GLint) -> [u8; 4] {
    let mut p = [0u8; 4];
    // SAFETY: one RGBA8 pixel.
    unsafe {
        glReadBuffer(GL_COLOR_ATTACHMENT0 + n as GLenum);
        glReadPixels(x, y, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, p.as_mut_ptr() as *mut c_void);
    }
    p
}

fn within(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 2)
}

fn mark() -> usize {
    jobs().len()
}

fn since(m: usize) -> Vec<SeenJob> {
    jobs()[m..].to_vec()
}

fn nibble(st: &V3dJobState, rt: u32) -> u32 {
    if rt == 0 {
        st.colormask & 0xf
    } else if st.rt_colormask_own {
        (st.rt_colormask >> (4 * (rt - 1))) & 0xf
    } else {
        st.colormask & 0xf
    }
}

/// The job of the one application draw since `m`: its state and target. The
/// RTs in `holes` (a GL_NONE slot) have no address, every other RT its own.
fn the_draw(what: &str, m: usize, rts: u32, holes: &[usize]) -> SeenJob {
    let j: Vec<SeenJob> = since(m).into_iter().filter(|j| j.draws > 0).collect();
    assert_eq!(j.len(), 1, "{what}: one job with a draw: {:?}", logs());
    assert_eq!(j[0].draws, 1, "{what}: one draw");
    assert_eq!(j[0].target.rts, rts, "{what}: render targets");
    let t = &j[0].target;
    let all: Vec<u32> =
        std::iter::once(t.address).chain(t.rt.iter().take(rts as usize - 1).map(|r| r.address)).collect();
    let mut live = Vec::new();
    for (n, a) in all.iter().enumerate() {
        assert_eq!(*a == 0, holes.contains(&n), "{what}: RT {n} address {a:#x} (holes {holes:?})");
        if *a != 0 {
            live.push(*a);
        }
    }
    live.sort();
    live.dedup();
    assert_eq!(live.len(), rts as usize - holes.len(), "{what}: distinct RT addresses {all:x?}");
    j[0].clone()
}

/// RT `n`'s GPU address of a hooked job's target (0: a hole).
fn rt_address(t: &V3dJobTarget, n: usize) -> u32 {
    if n == 0 {
        t.address
    } else {
        t.rt[n - 1].address
    }
}

/// The hooked job of the one application draw since `m`.
fn hooked_draw(what: &str, m: usize) -> HookJob {
    let j: Vec<HookJob> = hsince(m).into_iter().filter(|j| !j.draws.is_empty()).collect();
    assert_eq!(j.len(), 1, "{what}: one hooked job with a draw: {j:?}");
    assert_eq!(j[0].draws.len(), 1, "{what}: one hooked draw");
    assert_eq!(j[0].target.rts, 4, "{what}: four render targets");
    rgba_jobs_have_alpha(&j);
    j[0].clone()
}

/// The setup of the case: every limit 4, four textures COMPLETE.
fn case_fb() -> (TexFb, GLuint) {
    let (mut maxdb, mut maxca) = (0, 0);
    // SAFETY: plain GL calls.
    unsafe {
        glGetIntegerv(GL_MAX_DRAW_BUFFERS, &mut maxdb);
        glGetIntegerv(GL_MAX_COLOR_ATTACHMENTS, &mut maxca);
    }
    assert_eq!((maxdb, maxca), (4, 4), "the case does not SKIP (GL_MAX_DRAW_BUFFERS, GL_MAX_COLOR_ATTACHMENTS)");
    let prog = link();
    let fb = TexFb::new([false; 4], 4);
    assert_eq!(fb.status(), GL_FRAMEBUFFER_COMPLETE, "four RGBA8 textures: {:?}", logs());
    // SAFETY: four entries.
    unsafe { glDrawBuffers(4, ALL.as_ptr()) };
    assert_eq!(err(), GL_NO_ERROR, "mrt4 setup: {:?}", logs());
    setup(prog);
    (fb, prog)
}

/* ---- setup and teardown --------------------------------------------------------- */

#[test]
fn part0_setup_and_teardown_have_no_gl_error() {
    let _g = rig();
    let (fb, prog) = case_fb();
    finish();
    drop(fb);
    // SAFETY: a name this test made.
    unsafe { glDeleteProgram(prog) };
    assert_eq!(err(), GL_NO_ERROR, "mrt4 teardown: {:?}", logs());
}

/* ---- part 1: glClearBufferfv of each draw buffer -------------------------------- */

/// Fail-mask bits 0-3.
#[test]
fn part1_clearbuffer_of_each_draw_buffer() {
    let _g = rig();
    let (_fb, _prog) = case_fb();
    let m = mark();
    let hm = hmark();
    clear_each();
    finish();
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    /* the job hook: the four clears end in one job over four targets whose
     * clear words are the case's colours, RT n's own (rgba8 / rgba8_rt) */
    let hj = hsince(hm);
    assert!(!hj.is_empty() && hj.iter().all(|j| j.draws.is_empty()), "TLB clears, no draw: {hj:?}");
    rgba_jobs_have_alpha(&hj);
    let last = hj.last().unwrap();
    let c = last.clear.as_ref().unwrap();
    assert_eq!(last.target.rts, 4, "four targets");
    for (n, want) in CLEAR_WANT.iter().enumerate() {
        assert_eq!(clear_word(&last.target, c, n), word(*want), "RT {n}'s clear colour: {c:?}");
    }
    assert!(!c.load_rt0 && c.load_rt == [false; 3], "the clears replace the load: {c:?}");
    for (n, want) in CLEAR_WANT.iter().enumerate() {
        let got = px(n, TS / 2, TS / 2);
        assert!(within(got, *want), "clear attachment {n} = {got:?} want {:?}", want);
    }
    let j = since(m);
    assert!(j.iter().all(|j| j.draws == 0 && j.target.rts == 4), "TLB clears over four targets, no quad: {:?}", logs());
}

/* ---- part 2: the four-output quad ------------------------------------------------ */

/// Fail-mask bits 4-7: the draw reaches the job builder with four targets and
/// every write mask open (the colours drawn are the board's).
#[test]
fn part2_four_output_quad_draws_into_four_targets() {
    let _g = rig();
    let (_fb, _prog) = case_fb();
    clear_each();
    finish();
    let m = mark();
    let hm = hmark();
    quad_draw();
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    let hd = hooked_draw("part 2", hm);
    for n in 0..4 {
        assert_ne!(rt_address(&hd.target, n), 0, "RT {n} has an address");
        assert_eq!(nibble(&hd.draws[0], n as u32), 0xf, "hooked: RT {n} writes every channel");
    }
    let hc = hd.clear.as_ref().unwrap();
    assert!(hc.load_rt0 && hc.load_rt == [true; 3], "hooked: the clears are loaded: {hc:?}");
    let d = the_draw("part 2", m, 4, &[]);
    let (st, _, count) = &d.quads[0];
    assert_eq!(*count, 6, "the quad's six vertices");
    for rt in 0..4 {
        assert_eq!(nibble(st, rt), 0xf, "RT {rt} writes every channel");
    }
    assert!(!st.scissor && !st.blend_enabled, "no scissor, no blend");
    let c = d.clear.as_ref().expect("an ended job");
    assert!(c.load_rt0 && c.load_rt.iter().all(|l| *l), "the part-1 clears are loaded, not cleared again: {c:?}");
    for (n, want) in CLEAR_WANT.iter().enumerate() {
        let got = px(n, TS / 2, TS / 2);
        assert!(within(got, *want), "attachment {n}: the stand-in's draw leaves memory alone: {got:?}");
    }
}

/* ---- part 3: a GL_NONE slot between written targets ------------------------------- */

/// Fail-mask bits 8-11: the GL_NONE slot's RT must not be written. The host's
/// job has four RTs, RT 1 a hole (no address, mask 0); how the C job builder
/// (v3d_job.c, not run on the host) emits that hole is the board's.
#[test]
fn part3_gl_none_slot_between_written_targets() {
    let _g = rig();
    let (_fb, _prog) = case_fb();
    clear_each();
    // SAFETY: four entries.
    unsafe { glDrawBuffers(4, GAP.as_ptr()) };
    let m = mark();
    let hm = hmark();
    quad_draw();
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    let hd = hooked_draw("part 3", hm);
    assert_eq!(rt_address(&hd.target, 1), 0, "hooked: the GL_NONE slot's RT 1 is the hole (address 0)");
    for n in [0, 2, 3] {
        assert_ne!(rt_address(&hd.target, n), 0, "RT {n} has an address");
    }
    assert!(hd.draws[0].rt_colormask_own, "hooked: own masks");
    for (n, want) in [(0, 0xf), (1, 0), (2, 0xf), (3, 0xf)] {
        assert_eq!(nibble(&hd.draws[0], n), want, "hooked: RT {n}'s mask");
    }
    let d = the_draw("part 3", m, 4, &[1]);
    let (st, _, _) = &d.quads[0];
    assert!(st.rt_colormask_own, "RT 1..3 carry their own masks");
    assert_eq!(nibble(st, 1), 0, "the GL_NONE slot's RT 1 is not written");
    for rt in [0, 2, 3] {
        assert_eq!(nibble(st, rt), 0xf, "RT {rt} writes every channel");
    }
    let got = px(1, TS / 2, TS / 2);
    assert!(within(got, CLEAR_WANT[1]), "attachment 1 keeps its part-1 clear: {got:?}");
}

/* ---- part 4: the scissored clear of draw buffer 3 ----------------------------------- */

/// Fail-mask bits 12-14: clear-rt3-fix. The clear is one quad over four loaded
/// targets with the GL's box and every RT 1..3 mask open.
#[test]
fn part4_scissored_clear_of_attachment_3() {
    let _g = rig();
    let (_fb, _prog) = case_fb();
    clear_each();
    quad_draw();
    let magenta = [1.0f32, 0.0, 1.0, 1.0];
    let m = mark();
    let hm = hmark();
    // SAFETY: plain GL calls.
    unsafe {
        glEnable(GL_SCISSOR_TEST);
        glScissor(16, 16, 32, 32);
        glClearBufferfv(GL_COLOR, 3, magenta.as_ptr());
        glDisable(GL_SCISSOR_TEST);
    }
    finish();
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    let hd = hooked_draw("part 4", hm);
    let hs = &hd.draws[0];
    assert!(hs.scissor, "hooked: scissor on");
    assert_eq!(
        [hs.scissor_minx, hs.scissor_miny, hs.scissor_maxx, hs.scissor_maxy],
        [16, 16, 48, 48],
        "hooked: the box"
    );
    for n in 0..4 {
        assert_eq!(nibble(hs, n), 0xf, "hooked: RT {n}'s mask open");
    }
    let hc = hd.clear.as_ref().unwrap();
    assert!(hc.load_rt0 && hc.load_rt == [true; 3], "hooked: all four loaded, none TLB-cleared: {hc:?}");
    let j = since(m);
    assert_eq!(j.len(), 1, "one job: {:?}", logs());
    assert_eq!((j[0].target.rts, j[0].draws), (4, 1), "four targets, one quad");
    let c = j[0].clear.as_ref().expect("an ended job");
    assert!(c.load_rt0 && c.load_rt.iter().all(|l| *l), "all four targets are loaded");
    let (st, words, count) = &j[0].quads[0];
    assert_eq!(*count, 6, "a quad");
    assert_eq!(words.len(), 4, "one colour in the block");
    assert!(st.scissor, "scissor test on");
    assert_eq!([st.scissor_minx, st.scissor_miny, st.scissor_maxx, st.scissor_maxy], [16, 16, 48, 48], "the GL's box");
    for rt in 0..4 {
        assert_eq!(nibble(st, rt), 0xf, "RT {rt}: the quad writes every channel");
    }
    /* attachment 0 and the pixels outside the box are not touched by the quad */
    assert!(within(px(0, TS / 2, TS / 2), CLEAR_WANT[0]), "attachment 0 untouched");
    assert!(within(px(3, 4, 4), CLEAR_WANT[3]), "attachment 3 outside the box untouched");
}

/* ---- part 5: the register-budget pairs ------------------------------------------------ */

fn pair(fmt: [bool; 4], count: usize) {
    let _g = rig();
    let prog = link();
    let fb = TexFb::new(fmt, count);
    assert_eq!(fb.status(), GL_FRAMEBUFFER_COMPLETE, "{fmt:?} x {count}: {:?}", logs());
    // SAFETY: `count` entries.
    unsafe { glDrawBuffers(count as GLsizei, ALL.as_ptr()) };
    setup(prog);
    let m = mark();
    let hm = hmark();
    quad_draw();
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
    let hj: Vec<HookJob> = hsince(hm).into_iter().filter(|j| !j.draws.is_empty()).collect();
    assert_eq!(hj.len(), 1, "pair: one hooked job with a draw: {hj:?}");
    assert_eq!(hj[0].target.rts, count as u32, "pair: render targets");
    assert_eq!(hj[0].no_alpha_rt, [false; 3], "pair: every RT has alpha");
    for rt in 0..count {
        assert_ne!(rt_address(&hj[0].target, rt), 0, "pair: RT {rt} has an address");
        assert_eq!(nibble(&hj[0].draws[0], rt as u32), 0xf, "pair: hooked RT {rt} mask");
    }
    let d = the_draw("pair", m, count as u32, &[]);
    for rt in 0..count as u32 {
        assert_eq!(nibble(&d.quads[0].0, rt), 0xf, "RT {rt} writes every channel");
    }
    drop(fb);
    // SAFETY: a name this test made.
    unsafe { glDeleteProgram(prog) };
    assert_eq!(err(), GL_NO_ERROR, "{:?}", logs());
}

/// Fail-mask bits 15-18: 16F + 8 + 8 is COMPLETE and draws.
#[test]
fn part5a_pair_16f_8_8() {
    pair([true, false, false, false], 3);
}

/// Fail-mask bits 19-23: V3D takes 16F + 16F + 8 + 8 (no register budget).
#[test]
fn part5b_over_budget_16f_16f_8_8() {
    pair([true, true, false, false], 4);
}
