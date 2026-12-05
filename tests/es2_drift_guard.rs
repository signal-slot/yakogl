// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! ES 2.0 drift guard for three commits after 5b557b96d, which a host
//! analysis (plan #351, es2-drift-check) found cannot move an ES 2.0 answer
//! but which no host test guarded, on the X2 / i.MX8MP (GC7000UL, vivante)
//! and the Raspberry Pi 4 (V3D 4.2). Both boards' whole dEQP-GLES2 trees
//! promise 0 Fail and only the 34 accepted NotSupported. Everything is held
//! through the real GL core in a `report-es2` build, with the real back end
//! over a stand-in OSAL (vivante) or a recording back end (V3D). The expected
//! answers are ES 2.0's and the extensions the context lists, not today's
//! output.
//!
//! * 7f58523dd (vivante: SAMP_CTRL0 carries the depth compare from
//!   `GlesTextureBind::compare_op`). vivante only. ES 2.0 has no
//!   GL_TEXTURE_COMPARE_MODE, so every bind keeps the "no compare" bit
//!   (compare_op bit 4 set) and no SAMP_CTRL0 the draw writes may carry
//!   COMPARE_ENABLE (bit 17) or a compare function (bits 18-20): not for an
//!   RGBA8, an EXT_texture_rg or a half-float texture, nor for a
//!   GL_OES_depth_texture depth texture (the one ES 2.0 texture the R32F
//!   class holds), nor for the incomplete-texture stand-in. The draws are
//!   taken, as before.
//! * e715a4911 (gl/v3d: GL_RGBA32F in the 32-bit float class). Both paths.
//!   GL_OES_texture_float stays unlisted and no 32-bit float class is
//!   reachable from an ES 2.0 context: GL_FLOAT uploads and a sized GL_RGBA32F
//!   are errors and define no level; GL_HALF_FLOAT_OES uploads are taken in a
//!   class of at most 8 bytes a texel and draw.
//! * d3c73be59 (gl, v3d: an r8, rg8 or rg16f texture is drawn and cleared
//!   with its own channels only). Both paths for the extension string and the
//!   uploads (GL_EXT_texture_rg is listed and its GL_RED_EXT / GL_RG_EXT
//!   byte uploads store and sample as before); V3D for the draw: a texture
//!   RT of RGBA8, RGB8, RGB565 or RGBA4 takes the application's glColorMask
//!   as the state's `colormask` (alpha out only for a target with no alpha),
//!   no narrowing and no per-target mask. The one ES 2.0-reachable effect of
//!   the commit is pinned as it now is: an EXT_texture_rg RED_EXT / RG_EXT
//!   texture RT (complete in the ES 2.0 context) takes the mask limited to
//!   its own channels. The report notes it for the planner.
//!
//! What it cannot see: the GPU, and glClear's channel groups (they need the
//! recording back end to expose clear words; the existing
//! v3d_es2ctx_more_clears.rs covers the clear plans).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test es2_drift_guard
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 --test es2_drift_guard
//! ```
//!
//! The two sets are the vivante and V3D ES 2.0 rows of tools/check.sh. The
//! first V3D run compiles nothing extra (no v3d_job.c here).

#![cfg(all(
    feature = "host-test",
    feature = "shaderc-online",
    feature = "report-es2",
    any(feature = "gpu-vivante", feature = "gpu-v3d")
))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;
use yakogl::backend::gles_texfmt_bytes;
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context::GlTexture;
use yakogl::gl::draw::*;
#[cfg(feature = "gpu-v3d")]
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

/* ================= the vivante rig (tests/gc_es2ctx_drift_texstore.rs) ================= */

/// What one draw did, whichever back end.
#[derive(Debug)]
struct Drawn {
    err: GLenum,
    refused: bool,
    /// vivante: every SAMP_CTRL0 value written (empty on the V3D).
    #[cfg_attr(feature = "gpu-v3d", allow(dead_code))]
    samp_ctrl0: Vec<u32>,
    /// V3D: RT 0's colour write mask of the job state.
    #[cfg_attr(feature = "gpu-vivante", allow(dead_code))]
    colormask: Option<u32>,
    /// V3D: the draw carried a per-target mask or a second target.
    #[cfg_attr(feature = "gpu-vivante", allow(dead_code))]
    per_target: bool,
}

#[cfg(feature = "gpu-vivante")]
mod gc {
    use super::*;
    use std::collections::BTreeMap;
    use yakogl::vivante::backend::{gc_init, gc_refused_draws, gc_shutdown, yakogl_backend_vivante};
    use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
    use yakogl::vivante::regs::*;

    /* ---- the stand-in OSAL: host memory, and the streams the back end submits --------- */

    struct Alloc {
        mem: Box<[u64]>,
    }

    #[derive(Default)]
    struct Platform {
        allocs: BTreeMap<u64, Alloc>,
        bump: BTreeMap<u64, u64>,
        fence: i64,
        kicks: Vec<Vec<u32>>,
        faults: Vec<String>,
    }

    static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
    /// Serialises the tests: the OSAL pointer, the back end and `g_backend` are
    /// process-global.
    static SERIAL: Mutex<()> = Mutex::new(());

    fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
        let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(Platform::default))
    }

    unsafe extern "C" fn p_gpu_alloc(heap_base: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        if size == 0 || size > 1 << 30 {
            return -12;
        }
        with_platform(|p| {
            let mut mem = vec![0u64; size.div_ceil(8)].into_boxed_slice();
            let at = p.bump.entry(heap_base).or_insert(0);
            let gpu = heap_base + 0x1000 + *at;
            *at += (size as u64).div_ceil(4096) * 4096;
            let cpu = mem.as_mut_ptr() as *mut c_void;
            // SAFETY: the caller passes a writable descriptor.
            unsafe { *out = OsalGpuMem { cpu, gpu, phys: gpu, size, impl_: cpu } };
            p.allocs.insert(gpu, Alloc { mem });
            0
        })
    }

    unsafe extern "C" fn p_gpu_free(mem: *mut OsalGpuMem) -> i32 {
        // SAFETY: the caller passes a live descriptor.
        let m = unsafe { *mem };
        with_platform(|p| {
            /* leaked, not freed: a static of the library that still names the
             * block must find memory (tests/gc_npot_repeat.rs) */
            match p.allocs.remove(&m.gpu) {
                Some(a) => core::mem::forget(a.mem),
                None if !m.impl_.is_null() => {
                    p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu))
                }
                None => {}
            }
        });
        // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
        unsafe { *mem = OsalGpuMem::ZERO };
        0
    }

    unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

    /// The stream is kept and its fence raised; every kick completes at once.
    unsafe extern "C" fn p_submit(kick: *const c_void, len: usize) -> i64 {
        if len != core::mem::size_of::<GcKick>() {
            with_platform(|p| p.faults.push(format!("submit of a {len}-byte descriptor")));
            return -22;
        }
        // SAFETY: the back end passes a live GcKick of that size.
        let k = unsafe { *(kick as *const GcKick) };
        with_platform(|p| {
            if k.magic != GC_KICK_MAGIC {
                p.faults.push(format!("submit with magic 0x{:x}", k.magic));
                return -22;
            }
            let Some(a) = p.allocs.get(&k.stream_gpu) else {
                p.faults.push(format!("the kick's stream 0x{:x} is no allocation", k.stream_gpu));
                return -22;
            };
            // SAFETY: the allocation holds at least `stream_bytes` bytes.
            let words: &[u32] =
                unsafe { core::slice::from_raw_parts(a.mem.as_ptr() as *const u32, k.stream_bytes as usize / 4) };
            let words = words.to_vec();
            p.kicks.push(words);
            p.fence += 1;
            p.fence
        })
    }

    unsafe extern "C" fn p_wait(_fence: i64, _timeout_us: i64) -> i32 {
        0
    }

    unsafe extern "C" fn p_completed() -> i64 {
        with_platform(|p| p.fence)
    }

    unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
        use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
        if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
            return 0;
        }
        -22
    }

    static OSAL: OsalOps = OsalOps {
        init: None,
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: None,
        gpu_write: None,
        gpu_read: None,
        cache_flush: Some(p_cache),
        cache_invd: Some(p_cache),
        submit: Some(p_submit),
        wait: Some(p_wait),
        completed: Some(p_completed),
        reg_read: None,
        reg_write: None,
        query: Some(p_query),
        log: None,
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    };

    /* ---- GL plumbing ------------------------------------------------------------------- */

    fn with_backend<R>(case: impl FnOnce() -> R) -> R {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        with_platform(|p| {
            for (_, a) in core::mem::take(&mut p.allocs) {
                core::mem::forget(a.mem);
            }
            *p = Platform::default();
        });
        // SAFETY: SERIAL is held; the tables are statics.
        let ctx = unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &yakogl_backend_vivante;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(gc_init(), 0, "gc_init");
            let c = yakogl::gl::context::gl_context_create(64, 64);
            assert!(!c.is_null(), "context pool exhausted");
            c
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
        // SAFETY: the context made above.
        unsafe {
            yakogl::gl::context::gl_context_destroy(ctx);
            gc_shutdown();
        }
        let faults = with_platform(|p| core::mem::take(&mut p.faults));
        let r = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
        assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
        r
    }

    /// Every `(register, value)` a LOAD_STATE of the stream writes.
    fn writes(words: &[u32]) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < words.len() {
            let w = words[i];
            if w & 0xf800_0000 == GC_OP_LOAD_STATE {
                let count = ((w >> 16) & 0x3ff) as usize;
                let base = (w & 0xffff) * 4;
                for k in 0..count {
                    if let Some(v) = words.get(i + 1 + k) {
                        out.push((base + 4 * k as u32, *v));
                    }
                }
                i += 1 + count;
                continue;
            }
            i += match w & 0xf800_0000 {
                GC_OP_DRAW_INSTANCED => 4,
                GC_OP_STALL => 2,
                _ => 1,
            };
        }
        out
    }

    pub fn run<R>(case: impl FnOnce() -> R) -> R {
        with_backend(case)
    }

    /// Draw the bound program; every SAMP_CTRL0 value the draw's kicks wrote.
    pub fn draw() -> Drawn {
        static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
        let (kicks0, refused0) = (with_platform(|p| p.kicks.len()), gc_refused_draws());
        // SAFETY: TRI is static and outlives the draw.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            glFinish();
        }
        let e = unsafe { glGetError() };
        let words: Vec<u32> = with_platform(|p| {
            p.kicks[kicks0..]
                .iter()
                .flat_map(|k| writes(k))
                .filter(|(r, _)| (nte_descriptor_samp_ctrl0(0)..nte_descriptor_samp_ctrl0(64)).contains(r))
                .map(|(_, v)| v)
                .collect()
        });
        Drawn { err: e, refused: gc_refused_draws() != refused0, samp_ctrl0: words, colormask: None, per_target: false }
    }

    /// COMPARE_ENABLE (bit 17) and COMPARE_FUNC (bits 18-20) of SAMP_CTRL0.
    pub const COMPARE_BITS: u32 = GC_SAMP_COMPARE_ENABLE | samp_compare_func(7);
}

#[cfg(feature = "gpu-v3d")]
mod v3d {
    use super::*;
    use std::sync::{MutexGuard, Once};
    use yakogl::backend::{self, GlesDraw, GlesHeap, YakoglBackend, *};
    use yakogl::v3d::ffi::*;
    use yakogl::v3d::state;

    unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        let mem = Box::leak(vec![0u8; size].into_boxed_slice());
        let p = mem.as_mut_ptr();
        *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void };
        0
    }
    unsafe extern "C" fn m_gpu_free(_mem: *mut OsalGpuMem) -> i32 {
        0
    }
    unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
    unsafe extern "C" fn b_init() -> i32 {
        0
    }
    unsafe extern "C" fn b_heap_base(_heap: GlesHeap) -> u64 {
        0x1000_0000
    }
    unsafe extern "C" fn b_ok() -> i32 {
        0
    }

    /// What the back end was handed by one draw, and what the V3D made of it.
    #[derive(Clone, Debug)]
    struct Seen {
        num_targets: u8,
        per_target_mask: bool,
        target_color_mask: [u8; GLES_MAX_TARGETS],
        /// `state::refusal` / `state::unsupported`.
        refused: Option<&'static str>,
        /// `state::job_state`: the job's state, or its refusal.
        job: Result<V3dJobState, &'static str>,
    }

    static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

    unsafe extern "C" fn b_draw(d: *const GlesDraw) -> i32 {
        let d = &*d;
        if d.index_count == 0 {
            return 0;
        }
        SEEN.lock().unwrap().push(Seen {
            num_targets: d.num_targets,
            per_target_mask: d.per_target_mask,
            target_color_mask: d.target_color_mask,
            refused: state::refusal(d).or_else(|| state::unsupported(d)),
            job: state::job_state(d),
        });
        0
    }

    static OSAL: OsalOps = OsalOps {
        init: None,
        shutdown: None,
        gpu_alloc: Some(m_gpu_alloc),
        gpu_free: Some(m_gpu_free),
        mmu_map: None,
        map_phys: None,
        gpu_write: None,
        gpu_read: None,
        cache_flush: Some(m_cache),
        cache_invd: Some(m_cache),
        submit: None,
        wait: None,
        completed: None,
        reg_read: None,
        reg_write: None,
        query: None,
        log: None,
        wait_vblank: None,
        present: None,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    };

    static BACKEND: YakoglBackend = YakoglBackend {
        name: c"v3d-es2ctx-drift-colormask".as_ptr() as *const c_char,
        native_attrib_formats: 0,
        rt_rgba8888_is_bgra: false,
        mip_level_align: 0,
        compressed_blocks_in_rows: false,
        native_layered_textures: false,
        front_facing_shader_variant: false,
        etc1_decoded_at_upload: false,
        init: Some(b_init),
        shutdown: None,
        draw: Some(b_draw),
        flush: Some(b_ok),
        finish: Some(b_ok),
        finish_previous: None,
        kick_id: None,
        kick_pending: None,
        heap_base: Some(b_heap_base),
        counters: None,
        texture_released: None,
        surface_swapped: None,
        texture_uploaded: None,
        max_instance_divisor: 1,
        wait_kick: None,
        samples_texel_copies: false,
        attachment_gone: None,
        depth_resolve: None,
        query_begin: None,
        query_end: None,
        query_result: None,
        generate_mipmap: None,
        return_mipmap_chain: None,
        linear_row_align: 0,
        uniforms_host_only: false,
        ds_write: None,
        stencil_resolve: None,
        max_samples: 0,
    };

    /// One context for the whole file; the tests take turns on it.
    static LOCK: Mutex<()> = Mutex::new(());
    static ONCE: Once = Once::new();

    fn context() -> MutexGuard<'static, ()> {
        let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        ONCE.call_once(|| {
            // SAFETY: both tables are statics; the lock above serialises the tests.
            unsafe {
                osal_set_ops(&OSAL);
                backend::g_backend = &BACKEND;
                yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
                assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
            }
        });
        // SAFETY: plain GL calls.
        unsafe {
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
            glColorMask(1, 1, 1, 1);
            glDisable(GL_BLEND);
            glFinish();
        }
        SEEN.lock().unwrap().clear();
        // SAFETY: plain GL call.
        while unsafe { glGetError() } != GL_NO_ERROR {}
        g
    }

    pub fn run<R>(case: impl FnOnce() -> R) -> R {
        let _g = context();
        case()
    }

    /// Draw the bound program; what the back end saw.
    pub fn draw() -> Drawn {
        static TRI: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];
        SEEN.lock().unwrap().clear();
        // SAFETY: TRI is static and outlives the draw.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, TRI.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glDrawArrays(GL_TRIANGLES, 0, 3);
            glFinish();
        }
        let e = err();
        let seen = core::mem::take(&mut *SEEN.lock().unwrap());
        match seen.into_iter().last() {
            Some(s) => Drawn {
                err: e,
                refused: s.refused.is_some() || s.job.is_err(),
                samp_ctrl0: Vec::new(),
                colormask: s.job.ok().map(|j| j.colormask),
                per_target: s.num_targets > 1 || s.per_target_mask || s.target_color_mask != [0; GLES_MAX_TARGETS],
            },
            None => Drawn { err: e, refused: true, samp_ctrl0: Vec::new(), colormask: None, per_target: false },
        }
    }
}

#[cfg(feature = "gpu-vivante")]
use gc as rig;
#[cfg(feature = "gpu-v3d")]
use v3d as rig;

/* ---- GL plumbing, whichever back end --------------------------------------------- */

fn err() -> GLenum {
    // SAFETY: a plain GL call.
    unsafe { glGetError() }
}

fn extensions() -> Vec<String> {
    // SAFETY: the string is a static NUL-terminated one.
    let s = unsafe { core::ffi::CStr::from_ptr(glGetString(GL_EXTENSIONS) as *const c_char) };
    s.to_str().unwrap().split_ascii_whitespace().map(str::to_string).collect()
}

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

const FS_SAMPLE: &str =
    "precision mediump float;\nuniform sampler2D s;\nvoid main() { gl_FragColor = texture2D(s, vec2(0.5, 0.5)); }\n";
const FS_FLAT: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.25, 0.5, 0.75, 1.0); }\n";

/// A GLSL ES 1.00 program with attribute 0 `p` and `fs`, current.
fn program(fs: &str) {
    let v = shader(GL_VERTEX_SHADER, "attribute vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(GL_FRAGMENT_SHADER, fs);
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program did not link");
        glUseProgram(p);
        glViewport(0, 0, 8, 8);
    }
    assert_eq!(err(), GL_NO_ERROR, "program setup");
}

fn current_texture() -> &'static GlTexture {
    let c = yakogl::gl::context::current().expect("a current context");
    c.objs_ref().textures.iter().rfind(|t| t.used && t.target == GL_TEXTURE_2D).expect("the texture")
}

/// A new 2D texture, NEAREST and CLAMP (NPOT-legal), bound to unit 0, with a
/// w x h level 0 of `data`; the error the upload left.
fn texture(internal: GLenum, format: GLenum, ty: GLenum, w: i32, h: i32, data: Option<&[u8]>) -> GLenum {
    let mut tex: GLuint = 0;
    // SAFETY: plain GL calls; `data` holds the level.
    unsafe {
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE as GLint);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexImage2D(
            GL_TEXTURE_2D,
            0,
            internal as GLint,
            w,
            h,
            0,
            format,
            ty,
            data.map_or(core::ptr::null(), |d| d.as_ptr() as *const c_void),
        );
    }
    err()
}

/// A sampled draw of the bound texture 0: taken, no error.
fn sampled_draw(what: &str) -> Drawn {
    program(FS_SAMPLE);
    let d = rig::draw();
    assert_eq!(d.err, GL_NO_ERROR, "{what}: the draw's error");
    assert!(!d.refused, "{what}: the draw was refused: {d:?}");
    d
}

/* ---- e715a4911 and d3c73be59: the extension string and the uploads ------------------ */

/// e715a4911 moves GL_RGBA32F to a 32-bit class and d3c73be59 narrows the
/// r8/rg8/rg16f channels: neither may add or take a name from the ES 2.0 list.
#[test]
fn the_extension_string_keeps_the_float_and_rg_names() {
    rig::run(|| {
        let list = extensions();
        let has = |n: &str| list.iter().any(|e| e == n);
        for n in
            ["GL_OES_texture_half_float", "GL_EXT_texture_rg", "GL_OES_depth_texture", "GL_EXT_color_buffer_half_float"]
        {
            assert!(has(n), "{n} stays listed: {list:?}");
        }
        for n in [
            "GL_OES_texture_float",
            "GL_OES_texture_float_linear",
            "GL_EXT_color_buffer_float",
            "GL_EXT_float_blend",
            "GL_OES_texture_32bit",
            "GL_EXT_texture_norm16",
        ] {
            assert!(!has(n), "{n} stays unclaimed: {list:?}");
        }
    });
}

/// e715a4911: no 32-bit float texture from an ES 2.0 context. GL_FLOAT is not
/// an allowed type without GL_OES_texture_float (ES 2.0 3.7.1), a sized
/// GL_RGBA32F is ES 3.0's, and a refused upload defines nothing.
#[test]
fn rgba32f_and_float_uploads_are_refused() {
    rig::run(|| {
        for (name, format, comps) in [
            ("RGBA", GL_RGBA, 4),
            ("RGB", GL_RGB, 3),
            ("LUMINANCE_ALPHA", GL_LUMINANCE_ALPHA, 2),
            ("LUMINANCE", GL_LUMINANCE, 1),
            ("ALPHA", GL_ALPHA, 1),
        ] {
            let data = vec![0u8; 4 * 4 * comps * 4];
            assert_eq!(texture(format, format, GL_FLOAT, 4, 4, Some(&data)), GL_INVALID_ENUM, "{name}/GL_FLOAT");
            assert_eq!(current_texture().level_defined, 0, "{name}/GL_FLOAT defines no level");
        }
        for (name, internal, ty) in [
            ("RGBA32F/FLOAT", GL_RGBA32F, GL_FLOAT),
            ("RGBA32F/UNSIGNED_BYTE", GL_RGBA32F, GL_UNSIGNED_BYTE),
            ("RGBA32F/HALF_FLOAT", GL_RGBA32F, GL_HALF_FLOAT),
        ] {
            let data = vec![0u8; 4 * 4 * 16];
            let e = texture(internal, GL_RGBA, ty, 4, 4, Some(&data));
            assert!(
                [GL_INVALID_ENUM, GL_INVALID_VALUE, GL_INVALID_OPERATION].contains(&e),
                "{name}: an error, not 0x{e:x}"
            );
            assert_eq!(current_texture().level_defined, 0, "{name} defines no level");
        }
    });
}

/// e715a4911: the half-float type the list does give is taken for the formats
/// dEQP-GLES2 uploads, stored in a class of at most 8 bytes a texel (never the
/// 128-bit RGBA32F class), and the sampled draw is taken as before.
#[test]
fn half_float_oes_uploads_stay_narrow_and_draw() {
    rig::run(|| {
        for (name, format, comps) in [
            ("RGBA", GL_RGBA, 4),
            ("RGB", GL_RGB, 3),
            ("LUMINANCE_ALPHA", GL_LUMINANCE_ALPHA, 2),
            ("LUMINANCE", GL_LUMINANCE, 1),
            ("ALPHA", GL_ALPHA, 1),
        ] {
            let data: Vec<u8> = (0..4 * 4 * comps).flat_map(|_| 0x3800u16.to_le_bytes()).collect();
            assert_eq!(texture(format, format, GL_HALF_FLOAT_OES, 4, 4, Some(&data)), GL_NO_ERROR, "{name}");
            let t = current_texture();
            assert_eq!(t.level_defined & 1, 1, "{name}: level 0 defined");
            let bytes = gles_texfmt_bytes(t.texfmt) as usize;
            assert!(bytes <= 8, "{name}: {bytes} bytes a texel is not a 128-bit class");
            sampled_draw(name);
        }
    });
}

/// d3c73be59: GL_EXT_texture_rg textures (r8, rg8 and the half-float pair
/// rg16f) upload and sample as before: taken, defined, a class of at most
/// 8 bytes a texel, the draw taken.
#[test]
fn ext_texture_rg_uploads_store_and_sample_as_before() {
    rig::run(|| {
        for (name, format, comps) in [("RED_EXT", GL_RED_EXT, 1), ("RG_EXT", GL_RG_EXT, 2)] {
            let bytes = vec![0x80u8; 4 * 4 * comps];
            assert_eq!(
                texture(format, format, GL_UNSIGNED_BYTE, 4, 4, Some(&bytes)),
                GL_NO_ERROR,
                "{name}/UNSIGNED_BYTE"
            );
            let t = current_texture();
            assert_eq!(t.level_defined & 1, 1, "{name}: level 0 defined");
            assert!(gles_texfmt_bytes(t.texfmt) <= 8, "{name}: a narrow class");
            sampled_draw(name);
            let halves: Vec<u8> = (0..4 * 4 * comps).flat_map(|_| 0x3800u16.to_le_bytes()).collect();
            assert_eq!(
                texture(format, format, GL_HALF_FLOAT_OES, 4, 4, Some(&halves)),
                GL_NO_ERROR,
                "{name}/HALF_FLOAT_OES"
            );
            assert!(gles_texfmt_bytes(current_texture().texfmt) <= 8, "{name}/half: a narrow class");
            sampled_draw(name);
        }
    });
}

/* ---- 7f58523dd: vivante SAMP_CTRL0 depth compare ----------------------------------- */

/// ES 2.0 has no GL_TEXTURE_COMPARE_MODE, so no bind carries a compare: the
/// SAMP_CTRL0 words of a sampled draw keep COMPARE_ENABLE and COMPARE_FUNC
/// clear, for colour textures, for the GL_OES_depth_texture depth textures
/// (the R32F class, the only one the compare could reach) and for the
/// incomplete-texture stand-in. At least one word is seen per draw, so the
/// scan itself is checked.
#[cfg(feature = "gpu-vivante")]
#[test]
fn es2_binds_leave_the_samp_ctrl0_compare_bits_clear() {
    rig::run(|| {
        let mut cases: Vec<(&str, Drawn)> = Vec::new();
        let px = vec![0x40u8; 4 * 4 * 4];
        assert_eq!(texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, 4, 4, Some(&px)), GL_NO_ERROR);
        cases.push(("RGBA8", sampled_draw("RGBA8")));
        assert_eq!(texture(GL_RGB, GL_RGB, GL_UNSIGNED_SHORT_5_6_5, 4, 4, Some(&px)), GL_NO_ERROR);
        cases.push(("RGB565", sampled_draw("RGB565")));
        let rg = vec![0x40u8; 4 * 4 * 2];
        assert_eq!(texture(GL_RG_EXT, GL_RG_EXT, GL_UNSIGNED_BYTE, 4, 4, Some(&rg)), GL_NO_ERROR);
        cases.push(("RG_EXT", sampled_draw("RG_EXT")));
        let d16 = vec![0x40u8; 4 * 4 * 2];
        assert_eq!(texture(GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_UNSIGNED_SHORT, 4, 4, Some(&d16)), GL_NO_ERROR);
        cases.push(("depth16", sampled_draw("depth16")));
        let d32 = vec![0x40u8; 4 * 4 * 4];
        assert_eq!(texture(GL_DEPTH_COMPONENT, GL_DEPTH_COMPONENT, GL_UNSIGNED_INT, 4, 4, Some(&d32)), GL_NO_ERROR);
        cases.push(("depth32", sampled_draw("depth32")));
        /* depth with linear filtering, whose mip filter the compare would turn NEAREST */
        // SAFETY: plain GL calls on the bound depth texture.
        unsafe {
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR as GLint);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        }
        cases.push(("depth32 linear", sampled_draw("depth32 linear")));
        /* no level defined: the incomplete texture's stand-in */
        assert_eq!(texture(GL_RGBA, GL_RGBA, GL_UNSIGNED_BYTE, 4, 4, None), GL_NO_ERROR);
        cases.push(("undefined data", sampled_draw("undefined data")));
        // SAFETY: plain GL calls; a mip filter with no mip chain is incomplete.
        unsafe { glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint) };
        cases.push(("incomplete mip chain", sampled_draw("incomplete mip chain")));
        for (what, d) in cases {
            assert!(!d.samp_ctrl0.is_empty(), "{what}: the draw wrote no SAMP_CTRL0 (the scan is blind)");
            for w in &d.samp_ctrl0 {
                assert_eq!(w & rig::COMPARE_BITS, 0, "{what}: SAMP_CTRL0 0x{w:08x} carries a compare");
            }
        }
    });
}

/// A draw with no sampler at all writes nothing the compare could ride on.
#[cfg(feature = "gpu-vivante")]
#[test]
fn a_draw_without_a_texture_is_taken_as_before() {
    rig::run(|| {
        program(FS_FLAT);
        let d = rig::draw();
        assert_eq!((d.err, d.refused), (GL_NO_ERROR, false), "{d:?}");
        assert!(d.samp_ctrl0.iter().all(|w| w & rig::COMPARE_BITS == 0), "{d:?}");
    });
}

/* ---- d3c73be59: V3D colour mask of a texture render target -------------------------- */

/// d3c73be59 narrows the colour mask to the channels of an r8, rg8 or rg16f
/// texture render target in an ES 3.0 context. In an ES 2.0 one the targets
/// are RGBA8 / RGB8 / the packed 16-bit textures, which keep the
/// application's glColorMask (alpha out only without alpha bits) under every
/// one of the sixteen masks, with no per-target mask: the state of the parent
/// of d3c73be59, written out here.
#[cfg(feature = "gpu-v3d")]
#[test]
fn texture_render_targets_keep_the_application_color_mask() {
    for (name, format, ty, alpha) in [
        ("RGBA8", GL_RGBA, GL_UNSIGNED_BYTE, true),
        ("RGB8", GL_RGB, GL_UNSIGNED_BYTE, false),
        ("RGB565", GL_RGB, GL_UNSIGNED_SHORT_5_6_5, false),
        ("RGBA4", GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4, true),
    ] {
        rig::run(|| {
            let (mut fb, mut tex) = (0, 0);
            // SAFETY: room for one name each; the attachment named is there.
            unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexImage2D(GL_TEXTURE_2D, 0, format as GLint, 8, 8, 0, format, ty, core::ptr::null());
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
                assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE, "{name}");
            }
            assert_eq!(err(), GL_NO_ERROR, "{name}: storage and attach");
            program(FS_FLAT);
            for m in 0u8..16 {
                // SAFETY: plain GL call.
                unsafe { glColorMask(m & 1, (m >> 1) & 1, (m >> 2) & 1, (m >> 3) & 1) };
                let d = rig::draw();
                assert_eq!((d.err, d.refused, d.per_target), (GL_NO_ERROR, false, false), "{name} mask {m:#x}: {d:?}");
                let want = u32::from(m & if alpha { 0xf } else { 0x7 });
                assert_eq!(d.colormask, Some(want), "{name} mask {m:#x}: RT 0's colormask is the application's");
            }
            // SAFETY: names this test made.
            unsafe {
                glColorMask(1, 1, 1, 1);
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &fb);
                glDeleteTextures(1, &tex);
                glUseProgram(0);
            }
        });
    }
}

/// The one ES 2.0-reachable effect of d3c73be59, pinned as it now is: an
/// EXT_texture_rg texture (GL_RED_EXT, GL_RG_EXT) is a complete colour
/// attachment in the ES 2.0 context (as before), the draw is taken with no
/// per-target mask, and RT 0's colour mask is the application's glColorMask
/// limited to the format's channels (R: bit 0; RG: bits 0-1; alpha out), so
/// the texture reads 0 in the channels it lacks. No dEQP-GLES2 case draws
/// into one (fbo.completeness only asks for the status), so no answer of the
/// stage-1 tree depends on it; the test keeps the change from growing wider.
#[cfg(feature = "gpu-v3d")]
#[test]
fn ext_texture_rg_render_targets_take_their_own_channels_only() {
    for (name, format, channels, expect_complete) in
        [("RED_EXT", GL_RED_EXT, 0x1u8, EXT_RG_RT_COMPLETE), ("RG_EXT", GL_RG_EXT, 0x3u8, EXT_RG_RT_COMPLETE)]
    {
        rig::run(|| {
            let (mut fb, mut tex) = (0, 0);
            // SAFETY: room for one name each.
            let status = unsafe {
                glGenFramebuffers(1, &mut fb);
                glBindFramebuffer(GL_FRAMEBUFFER, fb);
                glGenTextures(1, &mut tex);
                glBindTexture(GL_TEXTURE_2D, tex);
                glTexImage2D(GL_TEXTURE_2D, 0, format as GLint, 8, 8, 0, format, GL_UNSIGNED_BYTE, core::ptr::null());
                glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
                glCheckFramebufferStatus(GL_FRAMEBUFFER)
            };
            while err() != GL_NO_ERROR {}
            assert_eq!(status == GL_FRAMEBUFFER_COMPLETE, expect_complete, "{name}: status 0x{status:x}");
            program(FS_FLAT);
            let d = rig::draw();
            if status == GL_FRAMEBUFFER_COMPLETE {
                assert_eq!((d.err, d.refused, d.per_target), (GL_NO_ERROR, false, false), "{name}: {d:?}");
                for m in 0u8..16 {
                    // SAFETY: plain GL call.
                    unsafe { glColorMask(m & 1, (m >> 1) & 1, (m >> 2) & 1, (m >> 3) & 1) };
                    let d = rig::draw();
                    assert_eq!(d.colormask, Some(u32::from(m & channels)), "{name} mask {m:#x}: {d:?}");
                }
            } else {
                assert_eq!(d.err, GL_INVALID_FRAMEBUFFER_OPERATION, "{name}: {d:?}");
            }
            // SAFETY: names this test made.
            unsafe {
                glBindFramebuffer(GL_FRAMEBUFFER, 0);
                glDeleteFramebuffers(1, &fb);
                glDeleteTextures(1, &tex);
                glUseProgram(0);
            }
        });
    }
}

/// Whether the ES 2.0 context completes an EXT_texture_rg texture as a colour
/// attachment (it does, as before d3c73be59).
#[cfg(feature = "gpu-v3d")]
const EXT_RG_RT_COMPLETE: bool = true;
