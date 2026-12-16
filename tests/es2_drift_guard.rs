// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The ES 2.0 context against three changes made after 5b557b96d, which the
//! stage-1 whole dEQP-GLES2 trees of the i.MX8MP (GC7000UL) and the Pi 4
//! (V3D 4.2) predate. None of them can move an ES 2.0 answer; this file holds
//! that, on a `report-es2` build, through the real GL core:
//!
//! * 7f58523dd, vivante: SAMP_CTRL0 carries the depth compare from
//!   `GlesTextureBind::compare_op` (COMPARE_ENABLE bit 17, the function in
//!   bits 18-20, a LINEAR mip filter turned NEAREST). ES 2.0 has no compare
//!   mode: glTexParameter of TEXTURE_COMPARE_MODE / _FUNC is GL_INVALID_ENUM
//!   and stores nothing. Held with the real Vivante back end over a stand-in
//!   OSAL that keeps the submitted stream: the sampler word of an RGBA8
//!   texture under each of the six minification filters, and of an
//!   OES_depth_texture depth texture under NEAREST and LINEAR, has bits 17-20
//!   clear, and a LINEAR mip filter stays LINEAR.
//! * e715a4911, v3d: GL_RGBA32F is stored in its own 32-bit float class. ES 2.0
//!   has no sized float format: GL_RGBA32F with GL_FLOAT or GL_UNSIGNED_BYTE
//!   and GL_RGBA with GL_FLOAT are errors, no level is defined, and no texture
//!   is left in the RGBA32F class (the GL_OES_texture_half_float texture stays
//!   in a 16-bit class).
//! * d3c73be59, v3d: an r8, rg8 or rg16f texture is drawn and cleared with its
//!   own channels only
//!   (`framebuffer::fb_target_channel_mask_n`). This ES 2.0 build keeps ES 3.0's
//!   GL_RED / GL_RG formats, so an R8 or RG8 texture is reachable: it stays
//!   framebuffer-complete (the answer dEQP-GLES2 reads) and its mask is the
//!   format's own channels, which only a sampler or a missing-channel readback
//!   sees; RG16F with GL_HALF_FLOAT is refused. Every texture ES 2.0 itself
//!   can render to (RGBA8, RGB8, RGB565, RGBA4, RGB5_A1) answers all four
//!   channels.
//!
//! What it cannot see: the boards. The depth-compare change is host-only; the
//! other two were found on the Pi 4's dEQP-GLES3.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2 --test es2_drift_guard
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2 --test es2_drift_guard
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,report-es2
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table,report-es2

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "report-es2"))]

#[cfg(feature = "gpu-vivante")]
mod vivante {
    use core::ffi::{c_char, c_void};
    use std::collections::BTreeMap;
    use std::ffi::CString;
    use std::sync::Mutex;
    use yakogl::gl::consts::*;
    use yakogl::gl::draw::*;
    use yakogl::gl::program::*;
    use yakogl::gl::shader::*;
    use yakogl::gl::state::*;
    use yakogl::gl::texture::*;
    use yakogl::gl::types::*;
    use yakogl::gl::vertex::*;
    use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
    use yakogl::vivante::kick::{GcKick, GC_KICK_MAGIC};
    use yakogl::vivante::regs::*;

    /// state_3d.xml.h VIVS_NTE_DESCRIPTOR_SAMP_CTRL0: MIP is bits 11-12
    /// (TEXTURE_FILTER, LINEAR = 2), COMPARE_ENABLE bit 17, the function 18-20.
    const COMPARE_BITS: u32 = 0xf << 17;
    const FILTER_LINEAR: u32 = 2;
    const FILTER_NEAREST: u32 = 1;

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
    /// Serialises the tests: the OSAL pointer, the back end and `g_backend` are process-global.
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
            if !m.impl_.is_null() && p.allocs.remove(&m.gpu).is_none() {
                p.faults.push(format!("gpu_free of 0x{:x}, which is no live allocation", m.gpu));
            }
        });
        // SAFETY: as above; a freed descriptor is cleared (the OSAL contract).
        unsafe { *mem = OsalGpuMem::ZERO };
        0
    }

    unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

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
            p.kicks.push(words.to_vec());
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

    /// Every `(register, value)` a LOAD_STATE of the stream writes, in order.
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

    /// Run `case` with the Vivante back end up on the stand-in OSAL and a fresh
    /// 64x64 context (so the default texture objects are pristine, as at the
    /// start of a CTS case group).
    fn on_gc7000(case: impl FnOnce()) {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: the guard serialises the tests; the tables are statics.
        let ctx = unsafe {
            osal_set_ops(&OSAL);
            yakogl::backend::g_backend = &yakogl::vivante::backend::yakogl_backend_vivante;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert_eq!(yakogl::vivante::backend::gc_init(), 0, "gc_init");
            let c = yakogl::gl::context::gl_context_create(64, 64);
            assert!(!c.is_null(), "context pool exhausted");
            c
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
        // SAFETY: the context made above.
        unsafe {
            yakogl::gl::context::gl_context_destroy(ctx);
            yakogl::vivante::backend::gc_shutdown();
        }
        let faults = with_platform(|p| {
            /* The memory is leaked, not freed, and the addresses keep counting up:
             * a static of the library that still names an earlier case's block
             * (a cache keyed by GPU address) must find memory, not a hole or a
             * different case's data. tests/es2_npot.rs leaks its blocks the same way. */
            for (_, a) in core::mem::take(&mut p.allocs) {
                core::mem::forget(a.mem);
            }
            core::mem::take(&mut p.faults)
        });
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
        assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
    }

    /* ---- GL plumbing (the CTS's calls, as in tests/es2_npot.rs) ---------------------------- */

    fn no_error(what: &str) {
        // SAFETY: a plain GL call.
        let e = unsafe { glGetError() };
        assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}, the CTS expects GL_NO_ERROR (expectError)");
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

    fn program(vs: &str, fs: &str) -> GLuint {
        // SAFETY: plain GL calls.
        unsafe {
            let p = glCreateProgram();
            glAttachShader(p, shader(GL_VERTEX_SHADER, vs));
            glAttachShader(p, shader(GL_FRAGMENT_SHADER, fs));
            glBindAttribLocation(p, 0, c"p".as_ptr());
            glLinkProgram(p);
            let mut ok: GLint = 0;
            glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "link failed");
            p
        }
    }

    const VS: &str = "attribute vec4 p;\nvarying vec2 v;\nvoid main() { v = p.xy * 0.5 + 0.5; gl_Position = p; }\n";
    const FS_2D: &str = "precision mediump float;\nuniform sampler2D s;\nvarying vec2 v;\nvoid main() { gl_FragColor = texture2D(s, v); }\n";

    static QUAD: [f32; 16] = [-1.0, -1.0, 0.5, 1.0, 1.0, -1.0, 0.5, 1.0, -1.0, 1.0, 0.5, 1.0, 1.0, 1.0, 0.5, 1.0];

    /// One quad of the texture bound to unit 0; the sampler word of slot 0 in
    /// the stream that carried it.
    fn sampler_word() -> u32 {
        let kicks0 = with_platform(|p| p.kicks.len());
        // SAFETY: plain GL calls; QUAD is a static.
        unsafe {
            glViewport(0, 0, 64, 64);
            let p = program(VS, FS_2D);
            glUseProgram(p);
            glUniform1i(glGetUniformLocation(p, c"s".as_ptr()), 0);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, QUAD.as_ptr() as *const c_void);
            glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
        }
        no_error("draw");
        // SAFETY: a plain GL call.
        unsafe { glFinish() };
        no_error("glFinish");
        let stream = with_platform(|p| {
            assert!(p.kicks.len() > kicks0, "the quad produced no kick");
            p.kicks.last().cloned().unwrap()
        });
        let w = writes(&stream);
        w.iter()
            .rev()
            .find(|(r, _)| *r == nte_descriptor_samp_ctrl0(0))
            .map(|(_, v)| *v)
            .expect("NTE_DESCRIPTOR_SAMP_CTRL0(0) was never written")
    }

    fn bind_texture() {
        let mut t: GLuint = 0;
        // SAFETY: one name; plain GL calls.
        unsafe {
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
        }
    }

    fn param(pname: GLenum, v: GLenum) {
        // SAFETY: a plain GL call.
        unsafe { glTexParameteri(GL_TEXTURE_2D, pname, v as GLint) };
    }

    #[test]
    fn es2_has_no_compare_parameters() {
        on_gc7000(|| {
            bind_texture();
            for (pname, v) in
                [(GL_TEXTURE_COMPARE_MODE, GL_COMPARE_REF_TO_TEXTURE), (GL_TEXTURE_COMPARE_FUNC, GL_GREATER)]
            {
                param(pname, v);
                assert_eq!(err(), GL_INVALID_ENUM, "pname 0x{pname:x} is not an ES 2.0 parameter");
                let mut got: GLint = -7;
                // SAFETY: one GLint.
                unsafe { glGetTexParameteriv(GL_TEXTURE_2D, pname, &mut got) };
                assert_eq!((err(), got), (GL_INVALID_ENUM, -7), "pname 0x{pname:x} reads back as an error");
            }
        });
    }

    fn err() -> GLenum {
        // SAFETY: a plain GL call.
        unsafe { glGetError() }
    }

    #[test]
    fn an_rgba8_texture_samples_without_the_compare() {
        for (name, min) in [
            ("NEAREST", GL_NEAREST),
            ("LINEAR", GL_LINEAR),
            ("NEAREST_MIPMAP_NEAREST", GL_NEAREST_MIPMAP_NEAREST),
            ("LINEAR_MIPMAP_NEAREST", GL_LINEAR_MIPMAP_NEAREST),
            ("NEAREST_MIPMAP_LINEAR", GL_NEAREST_MIPMAP_LINEAR),
            ("LINEAR_MIPMAP_LINEAR", GL_LINEAR_MIPMAP_LINEAR),
        ] {
            on_gc7000(|| {
                bind_texture();
                let px = [0x40u8; 4 * 4 * 4];
                // SAFETY: a 4x4 RGBA image.
                unsafe {
                    glTexImage2D(
                        GL_TEXTURE_2D,
                        0,
                        GL_RGBA as GLint,
                        4,
                        4,
                        0,
                        GL_RGBA,
                        GL_UNSIGNED_BYTE,
                        px.as_ptr().cast(),
                    );
                    glGenerateMipmap(GL_TEXTURE_2D);
                }
                param(GL_TEXTURE_MIN_FILTER, min);
                param(GL_TEXTURE_MAG_FILTER, GL_LINEAR);
                no_error(name);
                let w = sampler_word();
                assert_eq!(w & COMPARE_BITS, 0, "{name}: compare bits of 0x{w:08x}");
                let mip = (w >> 11) & 3;
                match min {
                    GL_LINEAR_MIPMAP_LINEAR | GL_NEAREST_MIPMAP_LINEAR => {
                        assert_eq!(mip, FILTER_LINEAR, "{name}: a LINEAR mip filter stays LINEAR")
                    }
                    GL_NEAREST_MIPMAP_NEAREST | GL_LINEAR_MIPMAP_NEAREST => assert_eq!(mip, FILTER_NEAREST, "{name}"),
                    _ => assert_eq!(mip, 0, "{name}: no mip filter"),
                }
            });
        }
    }

    #[test]
    fn a_depth_texture_samples_without_the_compare() {
        for (name, ty, bytes, min) in [
            ("UNSIGNED_SHORT NEAREST", GL_UNSIGNED_SHORT, 2usize, GL_NEAREST),
            ("UNSIGNED_SHORT LINEAR", GL_UNSIGNED_SHORT, 2, GL_LINEAR),
            ("UNSIGNED_INT NEAREST", GL_UNSIGNED_INT, 4, GL_NEAREST),
            ("UNSIGNED_INT LINEAR", GL_UNSIGNED_INT, 4, GL_LINEAR),
        ] {
            on_gc7000(|| {
                bind_texture();
                let px = vec![0x80u8; 4 * 4 * bytes];
                // SAFETY: a 4x4 depth image of `bytes` a texel.
                unsafe {
                    glTexImage2D(
                        GL_TEXTURE_2D,
                        0,
                        GL_DEPTH_COMPONENT as GLint,
                        4,
                        4,
                        0,
                        GL_DEPTH_COMPONENT,
                        ty,
                        px.as_ptr().cast(),
                    );
                }
                param(GL_TEXTURE_MIN_FILTER, min);
                param(GL_TEXTURE_MAG_FILTER, min);
                no_error(name);
                let w = sampler_word();
                assert_eq!(w & COMPARE_BITS, 0, "{name}: compare bits of 0x{w:08x}");
            });
        }
    }
}

#[cfg(feature = "gpu-v3d")]
mod v3d {
    use core::ffi::{c_char, c_void};
    use std::sync::Mutex;
    use yakogl::backend::{self, YakoglBackend, *};
    use yakogl::gl::consts::*;
    use yakogl::gl::framebuffer::*;
    use yakogl::gl::state::*;
    use yakogl::gl::texture::*;
    use yakogl::gl::types::*;
    use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};

    unsafe extern "C" fn m_gpu_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
        let mem = Box::leak(vec![0u8; size].into_boxed_slice());
        let p = mem.as_mut_ptr();
        // SAFETY: the caller passes a writable descriptor.
        unsafe {
            *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void }
        };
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
        name: c"es2-drift-guard".as_ptr() as *const c_char,
        native_attrib_formats: 0,
        rt_rgba8888_is_bgra: false,
        mip_level_align: 0,
        compressed_blocks_in_rows: false,
        native_layered_textures: false,
        front_facing_shader_variant: false,
        etc1_decoded_at_upload: false,
        init: Some(b_init),
        shutdown: None,
        draw: None,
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
        max_index_size: 0,
    };

    static LOCK: Mutex<()> = Mutex::new(());

    /// A fresh context on the stand-in back end, one test at a time.
    fn on_v3d(case: impl FnOnce()) {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: both tables are statics; the lock serialises the tests.
        let ctx = unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &BACKEND;
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            let c = yakogl::gl::context::gl_context_create(8, 8);
            assert!(!c.is_null(), "context pool exhausted");
            c
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(case));
        // SAFETY: the context made above.
        unsafe { yakogl::gl::context::gl_context_destroy(ctx) };
        if let Err(e) = r {
            std::panic::resume_unwind(e);
        }
    }

    fn err() -> GLenum {
        // SAFETY: a plain GL call.
        unsafe { glGetError() }
    }

    fn bind_texture() {
        let mut t: GLuint = 0;
        // SAFETY: one name; plain GL calls.
        unsafe {
            glGenTextures(1, &mut t);
            glBindTexture(GL_TEXTURE_2D, t);
        }
        assert_eq!(err(), GL_NO_ERROR);
    }

    fn texture_2d() -> &'static yakogl::gl::context::GlTexture {
        let c = yakogl::gl::context::current().expect("a current context");
        c.objs_ref().textures.iter().find(|t| t.used && t.target == GL_TEXTURE_2D).expect("the texture")
    }

    fn upload(internal: GLenum, format: GLenum, ty: GLenum) -> GLenum {
        let data = vec![0x3Cu8; 4 * 4 * 16];
        // SAFETY: the buffer holds 4x4 texels of up to 16 bytes.
        unsafe { glTexImage2D(GL_TEXTURE_2D, 0, internal as GLint, 4, 4, 0, format, ty, data.as_ptr().cast()) };
        err()
    }

    #[test]
    fn rgba32f_is_no_es2_format_and_no_texture_is_stored_in_its_class() {
        on_v3d(|| {
            bind_texture();
            for (name, internal, format, ty) in [
                ("RGBA32F FLOAT", GL_RGBA32F, GL_RGBA, GL_FLOAT),
                ("RGBA32F UNSIGNED_BYTE", GL_RGBA32F, GL_RGBA, GL_UNSIGNED_BYTE),
                ("RGBA FLOAT", GL_RGBA, GL_RGBA, GL_FLOAT),
            ] {
                assert_ne!(upload(internal, format, ty), GL_NO_ERROR, "{name}");
                assert_eq!(texture_2d().level_defined, 0, "{name}: a refused upload defines no level");
            }
            for (name, format) in [("RGBA", GL_RGBA), ("RGB", GL_RGB), ("LUMINANCE", GL_LUMINANCE)] {
                assert_eq!(upload(format, format, 0x8D61), GL_NO_ERROR, "{name} with HALF_FLOAT_OES");
                let t = texture_2d();
                assert_ne!(t.texfmt, GLES_TEXFMT_RGBA32F, "{name}: not the 32-bit float class");
                assert!(gles_texfmt_bytes(t.texfmt) <= 8, "{name}: a 16-bit class");
            }
        });
    }

    /// An R8 or RG8 texture is reachable from this ES 2.0 context (the build
    /// keeps ES 3.0's GL_RED / GL_RG formats), and the framebuffer-completeness
    /// answer dEQP-GLES2 reads is unchanged by d3c73be59: still complete. What
    /// d3c73be59 moves is the channels a draw writes (R; R and G; alpha stays
    /// set), which only a sampler of the texture or the readback of a missing
    /// channel can see. RG16F with ES 3.0's GL_HALF_FLOAT is refused as before.
    #[test]
    fn r8_and_rg8_textures_stay_framebuffer_complete() {
        on_v3d(|| {
            for (name, internal, format, mask) in [("R8", GL_R8, GL_RED, 0x9u8), ("RG8", GL_RG8, GL_RG, 0xb)] {
                let (mut fb, mut tex): (GLuint, GLuint) = (0, 0);
                // SAFETY: room for one name each.
                unsafe {
                    glGenFramebuffers(1, &mut fb);
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glGenTextures(1, &mut tex);
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glTexImage2D(
                        GL_TEXTURE_2D,
                        0,
                        internal as GLint,
                        8,
                        8,
                        0,
                        format,
                        GL_UNSIGNED_BYTE,
                        core::ptr::null(),
                    );
                    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
                }
                assert_eq!(err(), GL_NO_ERROR, "{name}");
                // SAFETY: a plain GL call.
                assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE, "{name}");
                let c = yakogl::gl::context::current().expect("a current context");
                assert_eq!(fb_target_channel_mask_n(c, 0), mask, "{name}: the format's own channels");
                // SAFETY: names made above.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                    glDeleteFramebuffers(1, &fb);
                    glDeleteTextures(1, &tex);
                }
            }
            bind_texture();
            assert_ne!(upload(GL_RG16F, GL_RG, GL_HALF_FLOAT), GL_NO_ERROR, "RG16F with GL_HALF_FLOAT");
        });
    }

    #[test]
    fn every_es2_render_texture_has_all_four_channels() {
        on_v3d(|| {
            for (name, ifmt, ty) in [
                ("RGBA8", GL_RGBA, GL_UNSIGNED_BYTE),
                ("RGB8", GL_RGB, GL_UNSIGNED_BYTE),
                ("RGB565", GL_RGB, GL_UNSIGNED_SHORT_5_6_5),
                ("RGBA4", GL_RGBA, GL_UNSIGNED_SHORT_4_4_4_4),
                ("RGB5_A1", GL_RGBA, GL_UNSIGNED_SHORT_5_5_5_1),
            ] {
                let (mut fb, mut tex): (GLuint, GLuint) = (0, 0);
                // SAFETY: room for one name each.
                unsafe {
                    glGenFramebuffers(1, &mut fb);
                    glBindFramebuffer(GL_FRAMEBUFFER, fb);
                    glGenTextures(1, &mut tex);
                    glBindTexture(GL_TEXTURE_2D, tex);
                    glTexImage2D(GL_TEXTURE_2D, 0, ifmt as GLint, 8, 8, 0, ifmt, ty, core::ptr::null());
                    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
                }
                assert_eq!(err(), GL_NO_ERROR, "{name}");
                // SAFETY: a plain GL call.
                assert_eq!(unsafe { glCheckFramebufferStatus(GL_FRAMEBUFFER) }, GL_FRAMEBUFFER_COMPLETE, "{name}");
                let c = yakogl::gl::context::current().expect("a current context");
                assert_eq!(fb_target_channel_mask_n(c, 0), 0xf, "{name}: drawn and cleared with every channel");
                // SAFETY: names made above.
                unsafe {
                    glBindFramebuffer(GL_FRAMEBUFFER, 0);
                    glDeleteFramebuffers(1, &fb);
                    glDeleteTextures(1, &tex);
                }
            }
        });
    }
}
