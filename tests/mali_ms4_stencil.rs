// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 multisample.stencil's sequence on a 4x default framebuffer
//! over the REAL Mali (Valhall) back end, on the host (plan #494 item
//! ms4-stencil).
//!
//! The case draws a stencil pattern with glStencilFunc(GL_ALWAYS, 1, 1) and
//! GL_REPLACE, reads the image (a flush: the frame ends), clears the colour
//! alone and draws a full quad with glStencilFunc(GL_EQUAL, 1, 1): the
//! second image must equal the first, edge pixels included, so each sample
//! must keep its own stencil across the flush
//! (VK-GL-CTS modules/gles2/functional/es2fMultisampleTests.cpp,
//! `SampleStencilCase`). On the OK3572-C it failed
//! (tools/cts/log/2026-12-24-ok3572-gles2-MS4-0e5a0f0e/) while
//! multisample.depth, which draws in one frame, passed: the 4x frame wrote
//! its D24S8 back as sample 0 alone (`Writeback MSAA` SINGLE) and the next
//! frame preloaded that one value into all four samples, so an edge pixel
//! came back all in or all out.
//!
//! The fix keeps a 4x frame's depth/stencil as Mesa keeps a multisampled
//! depth/stencil resource: the buffer is four sample images, the frame
//! writes them back LAYERED (`ZS.Surface Stride` one image), and the next
//! frame's Z/S preload reads each sample from its own image (a texture of
//! 4 samples over the four images, slice stride one image) in a pre-frame
//! draw that is multisampled and run once a sample, with the program that
//! fetches the sample it runs for (`preload::zs_samples`, a `txf_ms`;
//! Mesa 26.2.1 pan_fb_preload.c:162-179, 460-497, 1095, 1144-1145).
//!
//! The mock OSAL maps GPU addresses one to one onto host memory and runs
//! nothing: each kick's stream is read for its fragment jobs' framebuffer
//! descriptors, which are decoded at the submit. HOST-ONLY: what the GPU
//! draws from these descriptors is the board's to show (the item's run of
//! the MS4 image on the OK3572-C).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_ms4_stencil
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali"))]

use core::ffi::{c_char, c_void};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::context;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::framebuffer::glReadPixels;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::mali::cs::Instr;
use yakogl::mali::genxml::v10::*;
use yakogl::osal::mali::{OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_TILER_HEAP};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/// The window's side.
const WIN: u32 = 16;

/// What one fragment job's framebuffer descriptor says, decoded at the
/// submit (the slot's memory is written again two frames later).
#[derive(Clone, Debug)]
struct Fragment {
    params: FramebufferParameters,
    zs: Option<ZsTarget>,
    /// The Z/S part of the pre-frame draws (DCD 1), when pre frame 1 runs.
    zs_preload: Option<ZsPreload>,
}

#[derive(Clone, Debug)]
struct ZsPreload {
    flags: DcdFlags0,
    /// Each view's texture and plane, in texture order.
    views: Vec<(Texture, GenericPlane)>,
    /// The first 64 words at the program's address (its own and, past its
    /// end, whatever the code arena holds next).
    words: Vec<u64>,
}

static FRAGMENTS: Mutex<Vec<Fragment>> = Mutex::new(Vec::new());
static FENCES: AtomicI64 = AtomicI64::new(0);

fn read<const N: usize>(gpu: u64) -> [u8; N] {
    // SAFETY: the mock maps GPU addresses one to one onto live host
    // allocations (`m_alloc`), and the back end names only its own.
    unsafe { core::ptr::read_unaligned(gpu as *const [u8; N]) }
}

fn zs_preload_of(params: &FramebufferParameters) -> Option<ZsPreload> {
    if params.pre_frame_1 == PrePostFrameShaderMode::NEVER {
        return None;
    }
    let dcd = Draw::unpack(&read::<{ Draw::LENGTH }>(params.frame_shader_dcds + Draw::LENGTH as u64)).unwrap();
    let table = dcd.shader.resources & !63;
    let entry = Resource::unpack(&read::<{ Resource::LENGTH }>(table + 3 * Resource::LENGTH as u64)).unwrap();
    /* the table's size is in descriptor bytes, 32 a texture */
    let views = (0..entry.size / Texture::LENGTH as u64)
        .map(|k| {
            let tex =
                Texture::unpack(&read::<{ Texture::LENGTH }>(entry.address + k * Texture::LENGTH as u64)).unwrap();
            let plane = GenericPlane::unpack(&read::<32>(tex.surfaces)).unwrap();
            (tex, plane)
        })
        .collect();
    let spd = ShaderProgram::unpack_as(
        &read::<{ ShaderProgram::LENGTH }>(dcd.shader.shader & !63),
        &["Fragment coverage bitmask type", "Preload.R48-R63"],
    )
    .unwrap();
    let words: Vec<u64> = (0..64).map(|k| u64::from_le_bytes(read::<8>(spd.binary + 8 * k))).collect();
    Some(ZsPreload { flags: dcd.flags_0, views, words })
}

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    /* 4 KiB-aligned, as a GPU allocation is */
    let p = Box::leak(vec![0u8; size + 4096].into_boxed_slice()).as_mut_ptr() as usize;
    let p = p.next_multiple_of(4096) as *mut u8;
    // SAFETY: the caller passes a writable descriptor.
    unsafe {
        *out = OsalGpuMem { cpu: p as *mut c_void, gpu: p as u64, phys: p as u64, size, impl_: p as *mut c_void }
    };
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor.
    unsafe { *mem = OsalGpuMem::ZERO };
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}
/// Each RUN_FRAGMENT's framebuffer descriptor (registers 40-41, the low
/// bits flags) decoded; nothing runs.
unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<OsalMaliKick>());
    // SAFETY: the back end passes its kick of `len` bytes.
    let k = unsafe { &*kick.cast::<OsalMaliKick>() };
    let mut regs = [0u32; 128];
    for i in 0..k.stream_bytes as u64 / 8 {
        match Instr::decode(u64::from_le_bytes(read::<8>(k.stream_gpu + 8 * i))) {
            Ok(Instr::Move48(m)) => {
                regs[m.destination as usize] = m.immediate as u32;
                regs[m.destination as usize + 1] = (m.immediate >> 32) as u32;
            }
            Ok(Instr::Move32(m)) => regs[m.destination as usize] = m.immediate,
            Ok(Instr::RunFragment(_)) => {
                let ptr = u64::from(regs[40]) | u64::from(regs[41]) << 32;
                let fbd = ptr & !63;
                let params = FramebufferParameters::unpack(&read::<64>(fbd)).unwrap();
                let zs = params.has_zs_crc_extension.then(|| ZsTarget::unpack(&read::<64>(fbd + 128)).unwrap());
                let zs_preload = zs_preload_of(&params);
                FRAGMENTS.lock().unwrap().push(Fragment { params, zs, zs_preload });
            }
            _ => {}
        }
    }
    FENCES.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCES.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    const HEAP: OsalMaliHeap =
        OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };
    // SAFETY: the caller's buffer of `sz` bytes.
    unsafe {
        match what {
            OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => {
                *out.cast::<OsalMaliGpu>() = OsalMaliGpu::T6
            }
            OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => {
                *out.cast::<OsalMaliHeap>() = HEAP
            }
            _ => return -ENOTSUP,
        }
    }
    0
}
/// The library only calls the log hook as `log("%s", line)`.
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    // SAFETY: a NUL-terminated line.
    eprintln!("osal log: {}", unsafe { core::ffi::CStr::from_ptr(line) }.to_string_lossy());
}

static OSAL: OsalOps = OsalOps {
    init: Some(m_init),
    shutdown: None,
    gpu_alloc: Some(m_alloc),
    gpu_free: Some(m_free),
    mmu_map: None,
    map_phys: None,
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(m_cache),
    cache_invd: Some(m_cache),
    submit: Some(m_submit),
    wait: Some(m_wait),
    completed: Some(m_completed),
    reg_read: None,
    reg_write: None,
    query: Some(m_query),
    // SAFETY: see `m_log`: a two-pointer function has the variadic one's
    // calling convention for these arguments.
    log: Some(unsafe {
        core::mem::transmute::<
            unsafe extern "C" fn(*const c_char, *const c_char),
            unsafe extern "C" fn(*const c_char, ...),
        >(m_log)
    }),
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

fn shader(kind: GLenum, src: &str) -> GLuint {
    let c = std::ffi::CString::new(src).unwrap();
    // SAFETY: plain GL calls; the source outlives them.
    unsafe {
        let s = glCreateShader(kind);
        let p = c.as_ptr();
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{src}");
        s
    }
}

/// The stencil pattern's triangle: its long edge cuts pixels in two.
static TRIANGLE: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 1.0, -1.0, 0.0, 1.0, -1.0, 1.0, 0.0, 1.0];
/// Covers the whole window.
static FULL: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

fn draw(tri: &'static [f32; 12]) {
    // SAFETY: `tri` is static and outlives the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, tri.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glDrawArrays(GL_TRIANGLES, 0, 3);
    }
}

/// multisample.stencil on a 4x window: the frame after the read-back
/// starts from the stencil each sample had.
#[test]
fn the_4x_stencil_is_kept_and_preloaded_a_sample_each() {
    // SAFETY: the only test of this file, before any other GL call.
    unsafe {
        osal_set_ops(&OSAL);
        yakogl::backend::g_backend = &yakogl::mali::backend::yakogl_backend_mali;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        assert_eq!(yakogl::mali::backend::mali_init(), 0);
        assert!(!context::gl_context_create(WIN, WIN).is_null());
    }
    /* the window of dEQP's 4x config (EGL_SAMPLES 4) */
    context::current().expect("a current context").default_samples = 4;
    let v = shader(GL_VERTEX_SHADER, "attribute vec4 p;\nvoid main() { gl_Position = p; }\n");
    let f = shader(GL_FRAGMENT_SHADER, "precision mediump float;\nvoid main() { gl_FragColor = vec4(1.0); }\n");
    let mut pixel = [0u8; 4];
    // SAFETY: plain GL calls; `pixel` outlives the reads.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(p);

        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClearStencil(0);
        glClear(GL_COLOR_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glEnable(GL_STENCIL_TEST);
        glStencilFunc(GL_ALWAYS, 1, 1);
        glStencilOp(GL_KEEP, GL_KEEP, GL_REPLACE);
        draw(&TRIANGLE);
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel.as_mut_ptr().cast());
    }
    let first = FRAGMENTS.lock().unwrap().drain(..).collect::<Vec<_>>();
    // SAFETY: plain GL calls; `pixel` outlives the reads.
    unsafe {
        glClear(GL_COLOR_BUFFER_BIT);
        glStencilFunc(GL_EQUAL, 1, 1);
        glStencilOp(GL_KEEP, GL_KEEP, GL_KEEP);
        draw(&FULL);
        glReadPixels(0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel.as_mut_ptr().cast());
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
    let second = FRAGMENTS.lock().unwrap().drain(..).collect::<Vec<_>>();

    /* the pattern's frame: 4x, its stencil written back a sample an image */
    let image = 4 * WIN * WIN;
    let f1 = first.iter().find(|f| f.zs.is_some()).expect("the pattern's frame writes its depth/stencil back");
    let z1 = f1.zs.unwrap();
    assert_eq!(f1.params.sample_count, 4);
    assert_eq!(f1.params.pre_frame_1, PrePostFrameShaderMode::NEVER, "the stencil starts from its clear");
    assert_eq!(
        (z1.msaa, z1.row_stride, z1.surface_stride),
        (Msaa::LAYERED, 4 * WIN, image),
        "the D24S8 written back a sample an image (not SINGLE: sample 0 alone)"
    );

    /* the quad's frame: its stencil preloaded from the four images, each
     * sample its own */
    let f2 = second.iter().find(|f| f.zs.is_some()).expect("the quad's frame tests the stencil");
    let z2 = f2.zs.unwrap();
    assert_eq!((z2.base, z2.msaa, z2.surface_stride), (z1.base, Msaa::LAYERED, image), "the same sample images");
    assert_eq!(f2.params.pre_frame_1, PrePostFrameShaderMode::EARLY_ZS_ALWAYS, "the stencil is preloaded");
    let p = f2.zs_preload.as_ref().expect("the Z/S pre-frame draw");
    assert!(
        p.flags.multisample_enable && p.flags.evaluate_per_sample,
        "the pre-frame draw runs once a sample: {:?}",
        p.flags
    );
    assert!(!p.views.is_empty(), "the stencil is read as a texture");
    for (tex, plane) in &p.views {
        assert_eq!(tex.sample_count, 4, "a view of the four samples");
        assert_eq!(
            (plane.pointer, plane.row_stride, plane.slice_stride, plane.size),
            (z1.base, 4 * WIN, image, 4 * image),
            "the four sample images"
        );
    }
    /* the program fetches the sample it runs for (`txf_ms`) */
    let (z, s) = match p.views.len() {
        2 => (true, true),
        _ => (false, true),
    };
    let want = yakogl::shaderc::online::store::with_scratch(|a| {
        let mut out = vec![0u64; 64];
        let pr = yakogl::shaderc::online::mali::preload::zs_samples(&mut out, a, z, s).expect("it compiles");
        let mut w = pr.code.to_vec();
        while w.last() == Some(&0) {
            w.pop();
        }
        w
    })
    .expect("the scratch arena is free");
    let single = yakogl::shaderc::online::store::with_scratch(|a| {
        let mut out = vec![0u64; 64];
        yakogl::shaderc::online::mali::preload::zs(&mut out, a, z, s).expect("it compiles").code.to_vec()
    })
    .expect("the scratch arena is free");
    assert_ne!(want, single[..want.len().min(single.len())], "the per-sample program is not the 1x one");
    assert_eq!(p.words[..want.len()], want, "the per-sample Z/S preload program");
}
