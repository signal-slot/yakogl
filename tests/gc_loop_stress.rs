// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! gl_test case 281 `loopstress` (driver/tools/pvrlab/gl_test_loopstress.inc):
//! on the GC7000UL the loop arm's vertex program has a backward branch and
//! the control arm's has none. The case asks on the board whether the GPU
//! hang of glmark2's [loop] scenes (issue #36745) needs a vertex loop; this
//! test is what makes its arms an answer about that.
//!
//! The two arms a build can add: `loop-1pass` runs the loop arm's program,
//! word for word, with a limit of 1; `loop-noguard` is the loop compiled
//! under `gc_debug_set_loop_unguarded`, which still branches backward but has
//! no hidden counter and two jumps fewer. With the knob off again the loop
//! arm's words are the ones from before. `loop-1pass-noguard` is that program
//! with a limit of 1.
//!
//! The arms in a window run the loop arm's program where glmark2 runs it:
//! their frame differs from the loop arm's in the words a window changes and
//! in no other, and its colour goes into three buffers in turn.
//! `loop-window-scenes` remakes its program and mesh between two such frames,
//! with the control's program drawn in between, and `loop-window-paced` keeps
//! its frames a display's period apart (the case's `ls_pace`, compiled here).
//!
//! The shaders and the table of arms are the case's own, read from the .inc
//! file, and the
//! target, state and calls of a frame repeat `ls_arm`. The vertex program is
//! read from the memory the draw's own stream points the GPU at. The test
//! also holds the shape of a frame: one submit with one draw of 6144
//! vertices, whose swap waits for the frame before it and no other.
//!
//! Both back-end profiles of the part: the i.MX8MP's and, under
//! `vivante-imx8mn`, the i.MX 8M Nano's.
//!
//! How it runs: the real GL core and EGL and the real Vivante back end over
//! a stand-in OSAL that keeps every submitted stream (as
//! tests/gc_streams16.rs). The picture is the board's to check.
//!
//! gate: test host-test,gpu-vivante,shaderc-online
//! gate: test host-test,vivante-imx8mn,shaderc-online
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_loop_stress
//! cargo test --no-default-features --features host-test,vivante-imx8mn,shaderc-online --test gc_loop_stress
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_loop_stress
//! ```

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online"))]

use core::ffi::{c_char, c_void};
use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glDeleteBuffers, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glGetShaderiv, glShaderSource};
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::shaderc::online::select::{loop_unguarded, LOOP_CAP};
use yakogl::shaderc::online::vivante::{decode, listing};
use yakogl::vivante::backend::yakogl_backend_vivante;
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
    /// The newest kick done: a kick completes when it is waited for.
    done: i64,
    /// Every fence waited for, in order.
    waits: Vec<i64>,
    kicks: Vec<Vec<u32>>,
    /// The buffers shown, by GPU address.
    shown: Vec<u64>,
    faults: Vec<String>,
}

static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);

fn with_platform<R>(f: impl FnOnce(&mut Platform) -> R) -> R {
    let mut g = PLATFORM.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Platform::default))
}

unsafe extern "C" fn p_init(_arg: *mut c_void) -> i32 {
    0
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

/// A window's pages at an address of their own; nothing reads them here.
unsafe extern "C" fn p_map_phys(heap: u64, phys: u64, size: usize, flags: u32, out: *mut OsalGpuMem) -> i32 {
    // SAFETY: the caller's descriptor, which p_gpu_alloc fills.
    unsafe {
        let rc = p_gpu_alloc(heap, size, flags, out);
        if rc == 0 {
            (*out).phys = phys;
        }
        rc
    }
}

/// The case's `ls_present`: it takes every buffer and shows none.
unsafe extern "C" fn p_present(mem: *const OsalGpuMem, _w: u32, _h: u32, _stride: u32, _format: u32) -> i32 {
    // SAFETY: the library passes a live buffer.
    let gpu = unsafe { (*mem).gpu };
    with_platform(|p| p.shown.push(gpu));
    0
}

unsafe extern "C" fn p_cache(_cpu: *mut c_void, _n: usize) {}

/// The stream is kept and its fence raised; the kick runs until it is waited for.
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

unsafe extern "C" fn p_wait(fence: i64, _timeout_us: i64) -> i32 {
    with_platform(|p| {
        p.waits.push(fence);
        p.done = p.done.max(fence);
    });
    0
}

unsafe extern "C" fn p_completed() -> i64 {
    with_platform(|p| p.done)
}

unsafe extern "C" fn p_query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
    use yakogl::osal::{OSAL_QUERY_DRAW_STATS, OSAL_QUERY_GC_FRAME_OPEN};
    if (what == OSAL_QUERY_GC_FRAME_OPEN && out_sz == 4 && !out.is_null()) || what == OSAL_QUERY_DRAW_STATS {
        return 0;
    }
    -22
}

static OSAL: OsalOps = table(None);
/// What `ls_window_arms` makes of the table.
static OSAL_SHOWN: OsalOps = table(Some(p_present));

type Present = unsafe extern "C" fn(*const OsalGpuMem, u32, u32, u32, u32) -> i32;

const fn table(present: Option<Present>) -> OsalOps {
    OsalOps {
        init: Some(p_init),
        shutdown: None,
        gpu_alloc: Some(p_gpu_alloc),
        gpu_free: Some(p_gpu_free),
        mmu_map: None,
        map_phys: Some(p_map_phys),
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
        present,
        lock: None,
        unlock: None,
        thread_id: None,
        display_busy: None,
    }
}

/* ---- GL plumbing ------------------------------------------------------------------- */

/// Run `case` on the real Vivante back end over the stand-in OSAL, with an ES 2
/// context current on a pbuffer, or on an 800x600 window, as the case makes them.
fn with_surface<R>(window: bool, case: impl FnOnce(EGLDisplay, EGLSurface) -> R) -> R {
    // SAFETY: EGL calls with live handles and EGL_NONE-terminated lists; the tables are statics.
    unsafe {
        osal_set_ops(if window { &OSAL_SHOWN } else { &OSAL });
        yakogl::backend::g_backend = &yakogl_backend_vivante;
        yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
        let none = core::ptr::null_mut();
        let dpy = eglGetDisplay(none);
        assert_eq!(eglInitialize(dpy, none as *mut EGLint, none as *mut EGLint), 1, "eglInitialize");
        let es2 = [EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT];
        let list = if window {
            let rgb = [EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8];
            let ds = [EGL_DEPTH_SIZE, 24, EGL_STENCIL_SIZE, 8, EGL_NONE];
            [&[EGL_SURFACE_TYPE, EGL_WINDOW_BIT], &es2[..], &rgb, &ds].concat()
        } else {
            [&[EGL_SURFACE_TYPE, EGL_PBUFFER_BIT], &es2[..], &[EGL_NONE]].concat()
        };
        let (mut cfg, mut n): (EGLConfig, EGLint) = (none, 0);
        assert_eq!(eglChooseConfig(dpy, list.as_ptr(), &mut cfg, 1, &mut n), 1);
        assert_eq!(n, 1, "a config");
        let surf = if window {
            let format = GLES_NATIVE_FORMAT_XRGB8888;
            let mut win = GlesNativeWindow { phys: 0x5000_0000, width: 800, height: 600, stride_bytes: 3200, format };
            eglCreateWindowSurface(dpy, cfg, &mut win, core::ptr::null())
        } else {
            eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr())
        };
        let ctx = eglCreateContext(dpy, cfg, none, [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE].as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1, "eglMakeCurrent: 0x{:x}", eglGetError());
        eglSwapInterval(dpy, 0);
        let r = case(dpy, surf);
        eglMakeCurrent(dpy, none, none, none);
        eglDestroySurface(dpy, surf);
        eglTerminate(dpy);
        let faults = with_platform(|p| core::mem::take(&mut p.faults));
        assert!(faults.is_empty(), "the back end broke the OSAL contract: {faults:?}");
        r
    }
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: 0x{e:x}");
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

/* ---- the case ---------------------------------------------------------------------- */

const VERTICES: u32 = 32 * 32 * 6;
const FRAMES: usize = 6;
const CASE: &str = include_str!("../driver/tools/pvrlab/gl_test_loopstress.inc");

/// The C string `static const char <name>[] = "..." "...";` of the case: one
/// literal a line, `\n` the only escape.
fn case_string(name: &str) -> String {
    let decl = format!("static const char {name}[] =\n");
    let body = &CASE[CASE.find(&decl).unwrap_or_else(|| panic!("no {name} in the case")) + decl.len()..];
    let mut out = String::new();
    for line in body.lines() {
        let line = line.trim();
        let last = line.ends_with(';');
        let literal = line.trim_end_matches(';');
        let literal = literal.strip_prefix('"').and_then(|l| l.strip_suffix('"')).expect("a string literal");
        let literal = literal.replace("\\n", "\n");
        assert!(!literal.contains('\\'), "an escape this reader does not know: {literal}");
        out += &literal;
        if last {
            break;
        }
    }
    out
}

/// One submitted stream: its draws' vertex counts and the state it loads.
fn parse(words: &[u32]) -> (Vec<u32>, BTreeMap<u32, u32>) {
    let (mut draws, mut state) = (Vec::new(), BTreeMap::new());
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        match w & 0xf800_0000 {
            GC_OP_LOAD_STATE => {
                let count = ((w >> 16) & 0x3ff) as usize;
                for k in 0..count {
                    state.insert((w & 0xffff) * 4 + 4 * k as u32, words[i + 1 + k]);
                }
                /* a header and its words, padded to an even number */
                i += (1 + count).next_multiple_of(2);
            }
            GC_OP_DRAW_INSTANCED => {
                draws.push(words[i + 1] & 0x00ff_ffff);
                i += 4;
            }
            GC_OP_STALL => i += 2,
            _ => i += 1,
        }
    }
    (draws, state)
}

/// The vertex program a stream's state points the GPU at.
fn vertex_program(state: &BTreeMap<u32, u32>) -> Vec<[u32; 4]> {
    let (at, n) = (u64::from(state[&GC_VS_INST_ADDR]), state[&GC_VS_HALTI5_RANGE_HIGH] as usize);
    with_platform(|p| {
        let (base, a) = p.allocs.range(..=at).next_back().expect("the program's memory");
        let skip = (at - base) as usize / 16;
        a.mem
            .as_chunks::<2>()
            .0
            .iter()
            .skip(skip)
            .take(n)
            .map(|q| [q[0] as u32, (q[0] >> 32) as u32, q[1] as u32, (q[1] >> 32) as u32])
            .collect()
    })
}

/// The case's `#define <name> <number>`.
fn number(name: &str) -> u32 {
    let line = CASE.lines().find_map(|l| l.strip_prefix("#define ")?.strip_prefix(name)?.strip_prefix(' '));
    let word = line.and_then(|l| l.split_whitespace().next()).unwrap_or_else(|| panic!("no {name} in the case"));
    word.trim_end_matches('u').parse().expect("a number")
}

/// An arm of the case: its line in `ls_arms`.
struct Arm {
    bit: &'static str,
    name: &'static str,
    vs: &'static str,
    passes: GLint,
    unguarded: bool,
    /// Where it draws: LS_FBO, or one of the windows.
    target: &'static str,
}

/// The case's table of arms, one `{ LS_ARM_..., "name", shader, passes, unguarded, target },` a line.
fn case_arms() -> Vec<Arm> {
    CASE.lines()
        .filter_map(|l| l.trim().strip_prefix("{ LS_ARM_")?.strip_suffix(" },"))
        .map(|l| {
            let f: Vec<&str> = l.split(", ").collect();
            let [bit, name, vs, passes, unguarded, target] = f[..] else { panic!("an arm of six fields: {l}") };
            let passes =
                if passes == "LS_PASSES" { number(passes) as GLint } else { passes.parse().expect("a number") };
            Arm { bit, name: name.trim_matches('"'), vs, passes, unguarded: unguarded == "true", target }
        })
        .collect()
}

/// An arm's vertex program as the draw points the GPU at it.
struct Program {
    words: Vec<[u32; 4]>,
    listing: Vec<String>,
    /// (instruction, target)
    branches: Vec<(usize, usize)>,
    /// The draw's vertex constants, by state address.
    constants: BTreeMap<u32, u32>,
    /// The state each frame loads.
    frames: Vec<BTreeMap<u32, u32>>,
}

impl Program {
    fn new(arm: &str, words: Vec<[u32; 4]>, frames: Vec<BTreeMap<u32, u32>>) -> Program {
        let state = &frames[0];
        println!("{arm}: {} instructions", words.len());
        let (mut list, mut branches) = (Vec::new(), Vec::new());
        for (i, dw) in words.iter().enumerate() {
            let ins = decode::decode_instr(dw).expect("decodes");
            let mut text = String::new();
            listing::instr_text(&mut text, i, &ins).expect("lists");
            println!("  {}", text.trim_end());
            list.push(text);
            if ins.op().name.starts_with("branch") {
                branches.push((i, ins.get("TARGET").expect("a branch has a target") as usize));
            }
        }
        let constants =
            state.range(GC_SH_HALTI5_UNIFORMS_VS..GC_SH_HALTI5_UNIFORMS_PS).map(|(&a, &w)| (a, w)).collect();
        Program { words, listing: list, branches, constants, frames }
    }

    fn backward(&self) -> usize {
        self.branches.iter().filter(|(at, to)| to <= at).count()
    }

    /// The guard's tests: compares against the cap plus one.
    fn guards(&self) -> usize {
        let past = format!(" {}:s20", LOOP_CAP + 1);
        self.listing.iter().filter(|t| t.contains("cmp.ge.s32") && t.contains(&past)).count()
    }

    /// The integer increments: the source's `n++`, and the guard's counter.
    fn increments(&self) -> usize {
        self.listing.iter().filter(|t| t.contains("add.s32")).count()
    }
}

/// Set the knob as the case does: by its C setter where the build has it.
fn set_unguarded(on: bool) -> bool {
    #[cfg(feature = "test-knobs")]
    return loop_unguarded::gc_debug_set_loop_unguarded(i32::from(on)) != 0;
    #[cfg(not(feature = "test-knobs"))]
    loop_unguarded::set(on)
}

/// `ls_scene_begin`: a program in use with its vertex stream, and in a window
/// its own mesh.
struct Scene {
    prog: GLuint,
    vbo: GLuint,
    a_pos: GLuint,
    u_mvp: GLint,
}

impl Scene {
    fn begin(name: &str, vs: &str, passes: GLint, own_mesh: bool) -> Scene {
        // SAFETY: plain GL calls with live pointers.
        unsafe {
            let prog = glCreateProgram();
            glAttachShader(prog, shader(GL_VERTEX_SHADER, &case_string(vs)));
            glAttachShader(prog, shader(GL_FRAGMENT_SHADER, &case_string("ls_fs")));
            glLinkProgram(prog);
            let mut ok: GLint = 0;
            glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
            assert_eq!(ok, 1, "{name}: link failed");
            let vbo = if own_mesh { mesh() } else { 0 };
            glUseProgram(prog);
            glUniform1i(glGetUniformLocation(prog, c"u_passes".as_ptr()), passes);
            let a_pos = glGetAttribLocation(prog, c"a_pos".as_ptr()) as GLuint;
            glVertexAttribPointer(a_pos, 3, GL_FLOAT, 0, 12, core::ptr::null());
            glEnableVertexAttribArray(a_pos);
            Scene { prog, vbo, a_pos, u_mvp: glGetUniformLocation(prog, c"u_mvp".as_ptr()) }
        }
    }

    fn frame(&self, dpy: EGLDisplay, surf: EGLSurface) {
        let identity: [f32; 16] = core::array::from_fn(|i| if i % 5 == 0 { 1.0 } else { 0.0 });
        // SAFETY: as above; the surface is current.
        unsafe {
            glUniformMatrix4fv(self.u_mvp, 1, 0, identity.as_ptr());
            glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT);
            glDrawArrays(GL_TRIANGLES, 0, VERTICES as GLsizei);
            assert_eq!(eglSwapBuffers(dpy, surf), 1, "swap");
        }
    }

    fn end(self) {
        // SAFETY: as above.
        unsafe {
            glDisableVertexAttribArray(self.a_pos);
            glUseProgram(0);
            glDeleteProgram(self.prog);
            if self.vbo != 0 {
                glDeleteBuffers(1, &self.vbo);
            }
        }
    }
}

/// A bound buffer of the mesh's size.
fn mesh() -> GLuint {
    let (mut vbo, zero) = (0, vec![0.0f32; VERTICES as usize * 3]);
    // SAFETY: plain GL calls; glBufferData copies the array.
    unsafe {
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        let bytes = core::mem::size_of_val(zero.as_slice()) as GLsizeiptr;
        glBufferData(GL_ARRAY_BUFFER, bytes, zero.as_ptr() as *const c_void, GL_STATIC_DRAW);
    }
    vbo
}

/// `ls_state`.
fn state() {
    // SAFETY: plain GL calls.
    unsafe {
        glViewport(0, 0, 800, 600);
        glEnable(GL_DEPTH_TEST);
        glDepthFunc(GL_LEQUAL);
        glEnable(GL_CULL_FACE);
        glCullFace(GL_BACK);
        glClearColor(0.0, 0.0, 0.0, 1.0);
    }
}

/// Draw `FRAMES` frames of an arm as `ls_arm` does, hold each frame's shape,
/// and return the vertex program. LS_SCENES changes the scene before them.
fn arm(dpy: EGLDisplay, surf: EGLSurface, arm: &Arm) -> Program {
    let name = arm.name;
    let window = arm.target != "LS_FBO";
    assert!(!set_unguarded(arm.unguarded), "{name}: the knob was off");
    let mut scene = Scene::begin(name, arm.vs, arm.passes, window);
    let refused = yakogl::vivante::backend::gc_refused_draws();
    // SAFETY: a plain GL call.
    let finish = || unsafe { glFinish() };
    if arm.target == "LS_SCENES" {
        scene.frame(dpy, surf);
        finish();
        scene.end();
        let between = Scene::begin(name, "ls_vs_control", 5, true);
        for _ in 0..number("LS_BETWEEN") {
            with_platform(|p| p.kicks.clear());
            between.frame(dpy, surf);
        }
        let last = with_platform(|p| parse(&p.kicks[0]).1);
        let program = Program::new("between", vertex_program(&last), vec![last]);
        assert_eq!(program.branches, [], "{name}: a program without a loop between the scenes");
        between.end();
        scene = Scene::begin(name, arm.vs, arm.passes, true);
    }
    finish();
    let before = with_platform(|p| {
        p.kicks.clear();
        p.waits.clear();
        p.shown.clear();
        p.fence
    });
    for _ in 0..FRAMES {
        scene.frame(dpy, surf);
    }
    no_error(name);
    assert_eq!(yakogl::vivante::backend::gc_refused_draws(), refused, "{name}: no draw refused");
    let (kicks, waits) = with_platform(|p| (core::mem::take(&mut p.kicks), core::mem::take(&mut p.waits)));
    assert_eq!(kicks.len(), FRAMES, "{name}: one submit a frame");
    /* swap n waits for frame n - 1; the last frame still runs. The first
     * swap of a later arm or scene of a window finds its frame ended. */
    let want: Vec<i64> = (1..FRAMES as i64).map(|n| before + n).collect();
    let waits: Vec<i64> = waits.into_iter().filter(|&f| !window || f > before).collect();
    assert_eq!(waits, want, "{name}: each swap waits for the frame before it alone");
    let (draws, frames): (Vec<_>, Vec<_>) = kicks.iter().map(|k| parse(k)).unzip();
    for draws in &draws {
        assert_eq!(draws, &[VERTICES], "{name}: one draw a submit");
    }
    set_unguarded(false);
    let program = Program::new(name, vertex_program(&frames[0]), frames);
    scene.end();
    program
}

/// The states whose words differ between two frames.
fn differ(a: &BTreeMap<u32, u32>, b: &BTreeMap<u32, u32>) -> Vec<u32> {
    let all: std::collections::BTreeSet<u32> = a.keys().chain(b.keys()).copied().collect();
    all.into_iter().filter(|k| a.get(k) != b.get(k)).collect()
}

#[test]
fn each_arm_of_the_case_is_the_program_it_says() {
    let arms = case_arms();
    let names: Vec<_> = arms.iter().map(|a| (a.bit, a.name, a.target)).collect();
    let want = [
        ("LOOP", "loop", "LS_FBO"),
        ("ONE_PASS", "loop-1pass", "LS_FBO"),
        ("NO_GUARD", "loop-noguard", "LS_FBO"),
        ("CONTROL", "control", "LS_FBO"),
        ("ONE_PASS_NO_GUARD", "loop-1pass-noguard", "LS_FBO"),
        ("WINDOW", "loop-window", "LS_WINDOW"),
        ("WINDOW_SCENES", "loop-window-scenes", "LS_SCENES"),
        ("WINDOW_PACED", "loop-window-paced", "LS_PACED"),
    ];
    assert_eq!(names, want);
    let mut bits: Vec<u32> = arms.iter().map(|a| number(&format!("LS_ARM_{}", a.bit))).collect();
    bits.sort();
    assert_eq!(bits, [1, 2, 4, 8, 16, 32, 64, 128], "a bit of its own for each arm");
    assert!(CASE.contains("#define LOOPSTRESS_ARMS (LS_ARM_LOOP | LS_ARM_CONTROL)\n"), "the arms of a plain build");
    let (in_fbo, in_window) = arms.split_at(5);
    let (programs, again) = with_surface(false, |dpy, pb| {
        // SAFETY: plain GL calls; glBufferData copies the array.
        unsafe {
            let (mut tex, mut fbo, mut ds) = (0, 0, 0);
            glGenRenderbuffers(1, &mut ds);
            glBindRenderbuffer(GL_RENDERBUFFER, ds);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, 800, 600);
            glGenTextures(1, &mut tex);
            glBindTexture(GL_TEXTURE_2D, tex);
            let none = core::ptr::null();
            glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, 800, 600, 0, GL_RGBA, GL_UNSIGNED_BYTE, none);
            glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
            glGenFramebuffers(1, &mut fbo);
            glBindFramebuffer(GL_FRAMEBUFFER, fbo);
            glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, tex, 0);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, ds);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, ds);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        }
        mesh();
        state();
        no_error("the setup");
        let programs: Vec<Program> = in_fbo.iter().map(|a| arm(dpy, pb, a)).collect();
        (programs, arm(dpy, pb, &arms[0]))
    });
    let [looped, one_pass, no_guard, control, one_pass_no_guard] = &programs[..] else { panic!("five arms") };
    assert_eq!(looped.backward(), 1, "the loop arm's vertex program loops: {:?}", looped.branches);
    assert_eq!(looped.guards(), 1, "and has the guard");
    assert_eq!(control.branches, [], "the control arm's vertex program has no branch");

    assert_eq!(one_pass.words, looped.words, "one pass: the loop arm's program");
    let changed = |from: &Program, to: &Program| -> Vec<_> {
        let words = |a| (from.constants.get(&a).copied(), to.constants.get(&a).copied());
        differ(&from.constants, &to.constants).into_iter().map(words).collect()
    };
    let limit = [(Some(arms[0].passes as u32), Some(1))];
    assert_eq!(changed(looped, one_pass), limit, "one pass: the limit alone differs");

    assert_eq!(no_guard.backward(), 1, "no guard: it still loops: {:?}", no_guard.branches);
    assert_eq!(no_guard.guards(), 0, "no guard: no compare against the cap");
    assert_eq!((looped.increments(), no_guard.increments()), (2, 1), "no guard: only the source's own counter");
    assert_eq!(no_guard.branches.len() + 2, looped.branches.len(), "no guard: two jumps fewer");
    assert_eq!(no_guard.words.len() + 5, looped.words.len(), "no guard: its five instructions are gone");
    assert_eq!(no_guard.constants, looped.constants, "no guard: the same constants");

    assert_eq!(one_pass_no_guard.words, no_guard.words, "one pass, no guard: the unguarded program");
    assert_eq!(changed(no_guard, one_pass_no_guard), limit, "one pass, no guard: the limit alone differs");

    assert_eq!(again.words, looped.words, "the knob off again: the loop arm's words as before");

    with_surface(true, |dpy, ws| {
        state();
        no_error("the window's setup");
        for a in in_window {
            let p = arm(dpy, ws, a);
            let shown = with_platform(|p| core::mem::take(&mut p.shown));
            is_glmark2s_frame(a.name, &p, looped, &shown);
        }
        let mut buffer = 0;
        // SAFETY: live handles and a live pointer.
        unsafe { eglQueryContext(dpy, eglGetCurrentContext(), EGL_RENDER_BUFFER, &mut buffer) };
        assert_eq!(buffer, EGL_BACK_BUFFER, "the window has its ring");
    });
}

/// An arm in a window draws glmark2's frame: the loop arm's program, and
/// its words but for those a window changes.
fn is_glmark2s_frame(name: &str, p: &Program, looped: &Program, shown: &[u64]) {
    assert_eq!(p.words, looped.words, "{name}: the loop arm's program");
    /* the words of glmark2's [loop] frame, from its own streams (2027-01-01) */
    let window = BTreeMap::from([
        (GC_PA_VIEWPORT_SCALE_Y, (-300i32 << 16) as u32), /* y flipped */
        (GC_PA_CONFIG, 0x0041_2100),                      /* and the culled winding */
        (GC_RA_EARLY_DEPTH, 0x1500_0030),                 /* no early depth test */
        (GC_PE_DEPTH_CONFIG, 0x0004_1311),                /* late depth, linear rows */
        (GC_PE_COLOR_FORMAT, 0x0000_0705),                /* XRGB, its X byte not written */
        (GC_PE_LOGIC_OP, 0x000e_410c),                    /* single buffer mode of a linear target */
        (GC_RS_CONFIG, 0x0000_0606),                      /* the depth clear: linear, not tiled */
        (GC_RS_DEST_STRIDE, 832 * 4),                     /* a row of pixels */
        (FRAG_COORD_Y, (-1.0f32).to_bits()),              /* gl_FragCoord.y = 600 - y */
        (FRAG_COORD_Y + 4, 600.0f32.to_bits()),
    ]);
    let colour = |f: &BTreeMap<u32, u32>| f[&COLOUR_ADDRS[0]];
    for f in &p.frames {
        let changed = differ(&looped.frames[1], f);
        let (addresses, words): (Vec<u32>, Vec<u32>) = changed.into_iter().partition(|a| ADDRESSES.contains(a));
        let words: BTreeMap<u32, u32> = words.into_iter().map(|a| (a, f[&a])).collect();
        assert_eq!(words, window, "{name}: what differs from the loop arm's frame");
        assert!(COLOUR_ADDRS.iter().all(|a| addresses.contains(a)), "{name}: a colour buffer of its own");
        assert_eq!(f[&COLOUR_ADDRS[1]], colour(f), "{name}: both pipes draw into it");
    }
    let colours: Vec<u32> = p.frames.iter().map(colour).collect();
    let [a, b, c, rest @ ..] = &colours[..] else { panic!("six frames") };
    assert!(a != b && b != c && a != c, "{name}: three buffers: {colours:x?}");
    assert_eq!(rest, [*a, *b, *c], "{name}: in turn");
    /* each swap shows the frame before its own; an arm's first has none of its own to show */
    let want: Vec<u64> = colours[..FRAMES - 1].iter().map(|&a| a.into()).collect();
    assert!(shown.ends_with(&want), "{name}: shown {shown:x?} of {colours:x?}");

    let of_loop = looped.frames.iter().map(colour).collect::<Vec<_>>();
    assert_eq!(of_loop, [of_loop[0]; FRAMES], "the loop arm has one buffer");
    assert!(looped.frames[0][&GC_RA_EARLY_DEPTH] & GC_RA_EARLY_DEPTH_TEST_ENABLE != 0, "and early depth");
}

/// The colour buffer, a word for each pixel pipe.
const COLOUR_ADDRS: [u32; 2] = [pe_pipe_color_addr(0), pe_pipe_color_addr(1)];
/// Every state of a frame that holds an address and may differ: the colour
/// buffer, the depth buffer and its clear, the vertex stream and the programs.
const ADDRESSES: [u32; 8] = [
    pe_pipe_color_addr(0),
    pe_pipe_color_addr(1),
    pe_pipe_depth_addr(0),
    pe_pipe_depth_addr(1),
    rs_pipe_dest_addr(0),
    nfe_vertex_streams_base_addr(0),
    GC_VS_INST_ADDR,
    GC_PS_INST_ADDR,
];
/// The fragment constants gl_FragCoord.y is mirrored with: a factor and an offset.
const FRAG_COORD_Y: u32 = GC_SH_HALTI5_UNIFORMS_PS + 0x70;

/// Runs the case's `ls_pace` on a clock of its own: a frame takes `cost`
/// milliseconds, frame 100 takes 2000, as one that hangs does.
const PACE_CHECK: &str = r#"
int main(void)
{
	uint32_t now = 0, due = 0;

	for (int n = 1; n <= 300; n++) {
		uint32_t ms;

		printf("%u\n", now);
		now += n == 100 ? 2000u : 4u;
		ms = ls_pace(now, &due);
		now += ms;
	}
	return 0;
}
"#;

#[test]
fn the_paced_arm_starts_a_frame_every_display_period() {
    let (_, text) = CASE.split_once("static uint32_t ls_pace(").expect("ls_pace");
    let (body, _) = text.split_once("\n}\n").expect("its end");
    let source = format!(
        "#include <stdint.h>\n#include <stdio.h>\n#define LS_PACE {}u\nstatic uint32_t ls_pace({body}\n}}\n{PACE_CHECK}",
        number("LS_PACE")
    );
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gc_loop_stress");
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    let (src, exe) =
        (dir.join(format!("pace-{}.c", std::process::id())), dir.join(format!("pace-{}", std::process::id())));
    std::fs::write(&src, source).expect("the source");
    let cc = Command::new("cc")
        .env("TMPDIR", &dir)
        .args(["-std=gnu11", "-Wall", "-Wextra", "-Werror"])
        .arg(&src)
        .arg("-o")
        .arg(&exe)
        .status()
        .expect("cc runs");
    assert!(cc.success(), "the check builds");
    let out = Command::new(&exe).output().expect("the check runs");
    let _ = (std::fs::remove_file(&src), std::fs::remove_file(&exe));
    let starts: Vec<u32> = String::from_utf8(out.stdout).unwrap().lines().map(|l| l.parse().unwrap()).collect();
    assert_eq!(starts.len(), 300);
    let gaps: Vec<u32> = starts.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!(gaps[99], 2000, "the late frame");
    for (n, gap) in gaps.iter().enumerate().filter(|(n, _)| *n != 99) {
        assert!((16..=17).contains(gap), "frame {} starts {gap} ms after the one before it", n + 2);
    }
    /* 16.7 ms on average: 99 periods before the late frame */
    assert_eq!(starts[99], 99 * 167 / 10, "99 periods");
}
