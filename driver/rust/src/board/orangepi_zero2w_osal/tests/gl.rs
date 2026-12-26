// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The image `opi_gl_tri`'s GL program over the OSAL: the calls of
//! tools/probes/orangepi_zero2w/opi_gl_tri/src/gl_scene.c, its shaders read
//! from that file, through the GL stack, its Bifrost compile and its arch-7
//! back end, to this OSAL's `submit` on the G31 model. The job chains it is
//! given are held to tools/mali/panfrost/tests/opi_gl.walk, which that crate's
//! tests/opi_gl.rs makes by running the C file itself over its mock GPU: the
//! same frame through both OSALs, and the same calls here as in the image.

use super::*;
use crate::board::orangepi_zero2w_tri::tests::jm_walk;
use core::ffi::c_void;
use std::sync::atomic::{AtomicPtr, Ordering};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawElements;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::{glClear, glClearColor, glFinish, glGetError, glViewport};
use yakogl::gl::texture::{glBindTexture, glGenTextures, glTexImage2D, glTexParameteri};
use yakogl::gl::types::*;
use yakogl::osal::mali::*;
use yakogl::osal::{OsalGpuMem, OsalOps, OSAL_MEM_GPU_EXEC};

const SCENE: &str = include_str!("../../../../../../tools/probes/orangepi_zero2w/opi_gl_tri/src/gl_scene.c");
const WALK: &str = include_str!("../../../../../../tools/mali/panfrost/tests/opi_gl.walk");
/// The image's heap, and the mock's (tools/mali/panfrost/src/tri.rs
/// `HEAP_BYTES`): the walk's one difference.
const HEAP_BYTES: u64 = 16 << 20;
const MOCK_HEAP_BYTES: u64 = 128 << 20;
const WINDOW_BYTES: u64 = 1280 * 720 * 4;

struct Gl {
    r: Rig,
    /// The walk of each kick, before it ran.
    walks: Vec<Vec<String>>,
}

static GL: AtomicPtr<Gl> = AtomicPtr::new(core::ptr::null_mut());

fn with<R>(f: impl FnOnce(&mut Gl) -> R) -> R {
    let p = GL.load(Ordering::Acquire);
    assert!(!p.is_null());
    // SAFETY: the test's Gl, leaked; the library calls the ops from the
    // test's thread, one at a time.
    f(unsafe { &mut *p })
}

fn give(out: *mut OsalGpuMem, a: Result<Alloc, i32>) -> i32 {
    match a {
        Ok(a) => {
            let (cpu, impl_) = (a.cpu as *mut c_void, a.handle as *mut c_void);
            // SAFETY: the library's out-parameter.
            unsafe { *out = OsalGpuMem { cpu, gpu: a.gpu, phys: a.phys, size: a.size, impl_ } };
            0
        }
        Err(e) => e,
    }
}

unsafe extern "C" fn o_init(_: *mut c_void) -> i32 {
    use yakogl::shaderc::online::store;
    const SCRATCH: usize = 16 << 20;
    let scratch: &'static mut [u8] = Box::leak(vec![0u8; SCRATCH].into_boxed_slice());
    let keep: &'static mut [u64] = Box::leak(vec![0u64; store::KEEP_BYTES / 8].into_boxed_slice());
    // SAFETY: both leaked.
    unsafe {
        store::shc_online_lend_scratch(scratch.as_mut_ptr(), scratch.len())
            | store::shc_online_lend_keep(keep.as_mut_ptr().cast(), store::KEEP_BYTES)
    }
}
unsafe extern "C" fn o_alloc(_: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    with(|g| give(out, g.r.osal.alloc(size, flags & OSAL_MEM_GPU_EXEC != 0)))
}
unsafe extern "C" fn o_free(mem: *mut OsalGpuMem) -> i32 {
    // SAFETY: the library's descriptor.
    let m = unsafe { &mut *mem };
    let rc = if m.impl_.is_null() { 0 } else { with(|g| g.r.osal.free(m.gpu, m.impl_ as usize)) };
    *m = OsalGpuMem::ZERO;
    rc
}
unsafe extern "C" fn o_map_phys(_: u64, phys: u64, size: usize, _: u32, out: *mut OsalGpuMem) -> i32 {
    with(|g| give(out, g.r.osal.window(phys, size)))
}
unsafe extern "C" fn o_cache(_: *mut c_void, _: usize) {}
unsafe extern "C" fn o_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, size_of::<OsalMaliJobKick>());
    // SAFETY: a kick of the size checked.
    let k = unsafe { *kick.cast::<OsalMaliJobKick>() };
    with(|g| {
        let mut mem = jm_walk::Memory::new();
        mem.add(CARVE_VA, g.r.g.peek(g.r.mem.carve_pa, (g.r.mem.carve_bytes - WINDOW_BYTES) as usize));
        g.walks.push(jm_walk::walk(&[(k.vertex_tiler, &mem), (k.fragment, &mem)]));
        g.r.submit(k.vertex_tiler, k.fragment)
    })
}
unsafe extern "C" fn o_wait(fence: i64, _: i64) -> i32 {
    with(|g| g.r.osal.wait(fence))
}
unsafe extern "C" fn o_completed() -> i64 {
    with(|g| g.r.osal.completed())
}
unsafe extern "C" fn o_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    with(|g| {
        let i = *g.r.osal.ident().unwrap();
        // SAFETY: the caller's out-parameter, of the size checked.
        unsafe {
            match what {
                OSAL_QUERY_MALI_GPU if sz == size_of::<OsalMaliGpu>() => {
                    *out.cast::<OsalMaliGpu>() = OsalMaliGpu {
                        gpu_id: i.gpu_id,
                        tiler_features: i.tiler_features,
                        core_features: i.core_features,
                        ..OsalMaliGpu::default()
                    };
                }
                OSAL_QUERY_MALI_THREADS if sz == size_of::<OsalMaliThreads>() => {
                    *out.cast::<OsalMaliThreads>() = OsalMaliThreads {
                        max_threads: i.thread_max_threads,
                        tls_alloc: i.thread_tls_alloc,
                        shader_present: i.shader_present,
                    };
                }
                OSAL_QUERY_MALI_JM_HEAP if sz == size_of::<OsalMaliJmHeap>() => {
                    let (gpu, size) = g.r.osal.heap().unwrap();
                    *out.cast::<OsalMaliJmHeap>() = OsalMaliJmHeap { gpu, size };
                }
                OSAL_QUERY_MALI_FRAME_OPEN if sz == 4 => g.r.osal.frame_open(*out.cast::<u32>() != 0),
                _ => return -ENOTSUP,
            }
        }
        0
    })
}

static OPS: OsalOps = OsalOps {
    init: Some(o_init),
    shutdown: None,
    gpu_alloc: Some(o_alloc),
    gpu_free: Some(o_free),
    mmu_map: None,
    map_phys: Some(o_map_phys),
    gpu_write: None,
    gpu_read: None,
    cache_flush: Some(o_cache),
    cache_invd: Some(o_cache),
    submit: Some(o_submit),
    wait: Some(o_wait),
    completed: Some(o_completed),
    reg_read: None,
    reg_write: None,
    query: Some(o_query),
    log: None,
    wait_vblank: None,
    present: None,
    lock: None,
    unlock: None,
    thread_id: None,
    display_busy: None,
};

/// The C string literal `name` of gl_scene.c.
fn source(name: &str) -> String {
    let at = SCENE.find(&format!("static const char {name}[] =")).expect(name);
    let body = &SCENE[at..at + SCENE[at..].find("\";\n").expect("its end") + 1];
    body.lines().skip(1).map(|l| l.trim().trim_matches('"').replace("\\n", "\n")).collect()
}

/// # Safety
/// On the test's thread, with a current context, as every function below.
unsafe fn shader(kind: GLenum, src: &str) -> GLuint {
    let (p, n, mut ok) = (src.as_ptr().cast::<GLchar>(), src.len() as GLint, 0);
    // SAFETY: the caller's contract; the pointers live across the calls.
    unsafe {
        let s = glCreateShader(kind);
        glShaderSource(s, 1, &p, &n);
        glCompileShader(s);
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{src}");
        s
    }
}

unsafe fn texture(side: GLsizei, rgba: &[u8]) -> GLuint {
    let mut t = 0;
    // SAFETY: as in `shader`.
    unsafe {
        glGenTextures(1, &mut t);
        glBindTexture(GL_TEXTURE_2D, t);
        for (k, v) in [
            (GL_TEXTURE_MIN_FILTER, GL_NEAREST),
            (GL_TEXTURE_MAG_FILTER, GL_NEAREST),
            (GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE),
            (GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE),
        ] {
            glTexParameteri(GL_TEXTURE_2D, k, v as GLint);
        }
        let px = rgba.as_ptr().cast();
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, side, side, 0, GL_RGBA, GL_UNSIGNED_BYTE, px);
    }
    t
}

fn vertices() -> Vec<u8> {
    let colours = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [255; 3], [255; 3], [255; 3], [255; 3]];
    let mut v = vec![];
    for (i, c) in colours.iter().enumerate() {
        let (x, y) = ((i % 2) as f32, (i / 2 % 2) as f32);
        [2.0 * x - 1.0, 2.0 * y - 1.0].iter().for_each(|f: &f32| v.extend(f.to_le_bytes()));
        v.extend([c[0], c[1], c[2], 255u8]);
        [x, y].iter().for_each(|f| v.extend(f.to_le_bytes()));
    }
    v
}

/// gl_scene.c's `place`.
unsafe fn place(loc: GLint, x: f32, y: f32, w: f32, h: f32) {
    let (sx, sy) = (2.0f32 / 1280.0, 2.0f32 / 720.0);
    // SAFETY: as in `shader`.
    unsafe {
        let centre = ((x + w * 0.5) * sx - 1.0, 1.0 - (y + h * 0.5) * sy);
        glUniform4f(loc, w * 0.5 * sx, h * 0.5 * sy, centre.0, centre.1)
    };
}

unsafe fn scene(win: &mut GlesNativeWindow) {
    use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
    use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
    // SAFETY: as in `shader`.
    unsafe {
        let dpy = eglGetDisplay(core::ptr::null_mut());
        assert_ne!(eglInitialize(dpy, core::ptr::null_mut(), core::ptr::null_mut()), 0);
        let want =
            [EGL_SURFACE_TYPE, EGL_WINDOW_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_ALPHA_SIZE, 8, EGL_NONE];
        let (mut cfg, mut n) = (core::ptr::null_mut(), 0);
        assert!(eglChooseConfig(dpy, want.as_ptr(), &mut cfg, 1, &mut n) != 0 && n == 1);
        let one = [EGL_RENDER_BUFFER, EGL_SINGLE_BUFFER, EGL_NONE];
        let surf = eglCreateWindowSurface(dpy, cfg, win, one.as_ptr());
        let es2 = [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, core::ptr::null_mut(), es2.as_ptr());
        assert!(!surf.is_null() && eglMakeCurrent(dpy, surf, surf, ctx) != 0);

        let prog = glCreateProgram();
        glAttachShader(prog, shader(GL_VERTEX_SHADER, &source("s_vert")));
        glAttachShader(prog, shader(GL_FRAGMENT_SHADER, &source("s_frag")));
        for (i, name) in [c"pos", c"colour", c"uv"].iter().enumerate() {
            glBindAttribLocation(prog, i as GLuint, name.as_ptr());
        }
        glLinkProgram(prog);
        let mut ok = 0;
        glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1);
        glUseProgram(prog);
        let at = |n: &core::ffi::CStr| glGetUniformLocation(prog, n.as_ptr());
        let (u_place, u_tint) = (at(c"place"), at(c"tint"));
        glUniform1i(at(c"tex"), 0);

        let (v, idx, mut buf) = (vertices(), [0u16, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7], [0; 2]);
        glGenBuffers(2, buf.as_mut_ptr());
        glBindBuffer(GL_ARRAY_BUFFER, buf[0]);
        glBufferData(GL_ARRAY_BUFFER, v.len() as GLsizeiptr, v.as_ptr().cast(), GL_STATIC_DRAW);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, buf[1]);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, 24, idx.as_ptr().cast(), GL_STATIC_DRAW);
        for (i, n, ty, norm, off) in [(0, 2, GL_FLOAT, 0, 0), (1, 4, GL_UNSIGNED_BYTE, 1, 8), (2, 2, GL_FLOAT, 0, 12)] {
            glVertexAttribPointer(i, n, ty, norm, 20, off as *const c_void);
            glEnableVertexAttribArray(i);
        }
        let rows = [0x00u8, 0x7e, 0x60, 0x60, 0x7c, 0x60, 0x60, 0x00];
        let letter: Vec<u8> = rows
            .iter()
            .rev()
            .flat_map(|r| (0..8).map(move |x| if r >> (7 - x) & 1 == 1 { 255 } else { 0 }))
            .flat_map(|c| [c, c, c, 255])
            .collect();
        let (plain, f) = (texture(1, &[255; 4]), texture(8, &letter));

        glViewport(0, 0, 1280, 720);
        glClearColor(0.0, 64.0 / 255.0, 72.0 / 255.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glBindTexture(GL_TEXTURE_2D, plain);
        place(u_place, 128.0, 72.0, 1024.0, 576.0);
        glUniform4f(u_tint, 1.0, 1.0, 1.0, 1.0);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, core::ptr::null());
        glBindTexture(GL_TEXTURE_2D, f);
        place(u_place, 272.0, 104.0, 256.0, 256.0);
        glUniform4f(u_tint, 1.0, 128.0 / 255.0, 0.0, 1.0);
        glDrawElements(GL_TRIANGLES, 6, GL_UNSIGNED_SHORT, 12 as *const c_void);
        assert_ne!(eglSwapBuffers(dpy, surf), 0);
        glFinish();
        assert_eq!(glGetError(), GL_NO_ERROR);
    }
}

/// The library's state is the process's, and board::nanopc_t6_osal's test
/// draws in this one with another GPU: the program runs in a process of its
/// own, this test again.
#[test]
fn the_image_s_frame_reaches_the_gpu_as_the_mock_s_does() {
    const CHILD: &str = "YD_OPI_GL_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let name = std::thread::current().name().expect("the test's name").to_string();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success() && text.contains("1 passed"), "{text}{}", String::from_utf8_lossy(&out.stderr));
        return;
    }
    let g: &'static mut Gl = Box::leak(Box::new(Gl { r: rig_with(HEAP_BYTES, 16 << 20, WINDOW_BYTES), walks: vec![] }));
    let phys = g.r.mem.carve_pa + g.r.mem.carve_bytes - WINDOW_BYTES;
    GL.store(g, Ordering::Release);
    let mut win = GlesNativeWindow {
        phys,
        width: 1280,
        height: 720,
        stride_bytes: 5120,
        format: GLES_NATIVE_FORMAT_RGBA8888 | GLES_NATIVE_WINDOW_SCANOUT,
    };
    // SAFETY: OPS is a static; this process's one GL thread.
    unsafe {
        yakogl::osal::osal_set_ops(&OPS);
        scene(&mut win);
    }
    assert_eq!((yakogl::backend::yakogl_gpu_work_lost(), yakogl::backend::yakogl_draws_refused()), (0, 0));
    with(|g| {
        let size = |n: u64| format!("tiler/context/heap/desc/size: {n}");
        let want: Vec<String> = WALK
            .lines()
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.replace(&size(MOCK_HEAP_BYTES), &size(HEAP_BYTES)))
            .collect();
        assert_eq!(g.walks.len(), 1, "one kick");
        for (mine, want) in g.walks[0].iter().zip(&want) {
            assert_eq!(mine, want);
        }
        assert_eq!(g.walks[0].len(), want.len());
        let c = g.r.osal.counts();
        assert_eq!((c.kicks, c.chains, c.lost, c.held_pages), (1, [1, 1], 0, 0));
    });
}
