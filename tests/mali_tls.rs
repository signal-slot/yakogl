// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali back end's thread-local storage through the GL core on a mock
//! OSAL (plan #543, item snir-tls; issue #11251).
//!
//! The shader NIR path keeps a local array read at a run-time index in the
//! thread's scratch memory (tests/mali_snir_tmpdyn.rs) and reports its bytes
//! a thread (`MaliShader::tls_size`, Mesa's `info.tls_size`). The back end
//! (src/mali/backend.rs) gives that size to the draw's programs
//! (`frame::Program::tls_size`) and, when the frame is submitted, makes the
//! slot's storage for every thread the GPU runs at once
//! (`frame::alloc_thread_storage`, Mesa's `panfrost_batch_get_scratchpad`
//! and `pan_get_total_stack_size`) from the thread counts the OSAL answers
//! (`OSAL_QUERY_MALI_THREADS`); the frame's Local Storage descriptor names
//! it (`GENX(pan_emit_tls)`).
//!
//! The mock records, at every submit, the kick's stream and the bytes of
//! every buffer the back end holds.
//!
//! * A program that uses no thread-local storage (every program of the old
//!   walks) builds the same frames, byte for byte and buffer for buffer,
//!   whether the OSAL answers the thread query or not (an OSAL that does not
//!   is what the back end was before the query existed): nothing is
//!   allocated and nothing in the frame moves.
//! * With `mali-shader-nir`: dEQP-GLES2's
//!   `indexing.tmp_array.float_const_write_dynamic_read_fragment` (the
//!   fixture of tests/mali_snir_tmpdyn.rs) draws unrefused; a buffer of
//!   `tls_total_bytes` for the T6's threads (and the page its storage is
//!   aligned in) is made, and the Local Storage descriptor names it with
//!   Mesa's shift and packed addressing. On an OSAL without thread counts
//!   that draw is refused by name instead (`NOT_BUILT_THREAD_COUNTS`).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_tls
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_tls
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir

#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-mali", not(feature = "report-es2")))]

use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once};
use yakogl::backend;
use yakogl::gl::buffer::glBindBuffer;
use yakogl::gl::consts::*;
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::{glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::osal::mali::{
    OsalMaliGpu, OsalMaliHeap, OsalMaliKick, OsalMaliThreads, OSAL_QUERY_MALI_GPU, OSAL_QUERY_MALI_THREADS,
    OSAL_QUERY_MALI_TILER_HEAP,
};
use yakogl::osal::{osal_set_ops, OsalGpuMem, OsalOps};
use yakogl::util::ENOTSUP;

/* ---- the Mali over a mock OSAL ------------------------------------------ */

const GPU: OsalMaliGpu = OsalMaliGpu::T6;
const THREADS: OsalMaliThreads = OsalMaliThreads::T6;
const HEAP: OsalMaliHeap =
    OsalMaliHeap { ctx_gpu: 0x8000_0001_5000, first_chunk_gpu: 0x8000_00a0_0000, chunk_size: 2 << 20, reserved: 0 };

/// Every buffer is this far from the next: the largest the mock makes.
const SPAN: u64 = 64 << 20;
/// The numbering of the back end's buffers after a [`restart`]: the same
/// numbers, so the same GPU addresses, in every run.
const RESTART_BASE: u64 = 1000;

/// Buffers made so far: each one's GPU VA is its number times [`SPAN`].
static ALLOCS: AtomicU64 = AtomicU64::new(0);
/// Every buffer's own id (the OSAL's handle), never reused.
static IDS: AtomicU64 = AtomicU64::new(0);
/// The run a buffer was made in ([`restart`]): a submit records the
/// buffers of the current run only (the back end keeps some across a
/// restart, which have the same numbers as the run's own).
static RUN: AtomicU64 = AtomicU64::new(0);
static FENCES: AtomicI64 = AtomicI64::new(0);
/// Whether the OSAL answers `OSAL_QUERY_MALI_THREADS`.
static ANSWER_THREADS: AtomicBool = AtomicBool::new(false);

/// A live buffer: its number, GPU address, CPU memory and size.
#[derive(Clone, Copy)]
struct Live {
    id: u64,
    run: u64,
    n: u64,
    gpu: u64,
    cpu: usize,
    size: usize,
}

static LIVE: Mutex<Vec<Live>> = Mutex::new(Vec::new());

/// What a submit saw: the stream's words, then every buffer of the back
/// end's (numbered from [`RESTART_BASE`]) with its address and bytes.
#[derive(Clone, PartialEq, Eq)]
struct Kick {
    stream: Vec<u8>,
    buffers: Vec<(u64, Vec<u8>)>,
}

static KICKS: Mutex<Vec<Kick>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "C" fn m_alloc(_heap: u64, size: usize, _flags: u32, out: *mut OsalGpuMem) -> i32 {
    let n = ALLOCS.fetch_add(1, Ordering::Relaxed) + 1;
    assert!(size as u64 <= SPAN, "a buffer of {size} bytes");
    let cpu = Box::leak(vec![0u64; size.div_ceil(8)].into_boxed_slice()).as_mut_ptr().cast::<c_void>();
    let gpu = 0x40_0000_0000 + n * SPAN;
    let id = IDS.fetch_add(1, Ordering::Relaxed) + 1;
    *out = OsalGpuMem { cpu, gpu, phys: 0, size, impl_: id as *mut c_void };
    lock(&LIVE).push(Live { id, run: RUN.load(Ordering::Relaxed), n, gpu, cpu: cpu as usize, size });
    0
}
unsafe extern "C" fn m_free(mem: *mut OsalGpuMem) -> i32 {
    let id = (*mem).impl_ as u64;
    if id != 0 {
        lock(&LIVE).retain(|l| l.id != id);
    }
    *mem = OsalGpuMem::ZERO;
    0
}
unsafe extern "C" fn m_cache(_cpu: *mut c_void, _n: usize) {}
unsafe extern "C" fn m_init(_arg: *mut c_void) -> i32 {
    0
}
unsafe extern "C" fn m_submit(kick: *const c_void, len: usize) -> i64 {
    assert_eq!(len, core::mem::size_of::<OsalMaliKick>());
    let k = *kick.cast::<OsalMaliKick>();
    let live = lock(&LIVE).clone();
    let bytes = |l: &Live| core::slice::from_raw_parts(l.cpu as *const u8, l.size).to_vec();
    let run = RUN.load(Ordering::Relaxed);
    let s = live
        .iter()
        .find(|l| l.run == run && l.gpu <= k.stream_gpu && k.stream_gpu < l.gpu + l.size as u64)
        .expect("the stream");
    let at = (k.stream_gpu - s.gpu) as usize;
    let stream = bytes(s)[at..at + k.stream_bytes as usize].to_vec();
    let buffers = live.iter().filter(|l| l.run == run && l.n > RESTART_BASE).map(|l| (l.gpu, bytes(l))).collect();
    lock(&KICKS).push(Kick { stream, buffers });
    FENCES.fetch_add(1, Ordering::Relaxed) + 1
}
unsafe extern "C" fn m_wait(_fence: i64, _timeout_us: i64) -> i32 {
    0
}
unsafe extern "C" fn m_completed() -> i64 {
    FENCES.load(Ordering::Relaxed)
}
unsafe extern "C" fn m_query(what: u32, out: *mut c_void, sz: usize) -> i32 {
    match what {
        OSAL_QUERY_MALI_GPU if sz == core::mem::size_of::<OsalMaliGpu>() => *out.cast::<OsalMaliGpu>() = GPU,
        OSAL_QUERY_MALI_TILER_HEAP if sz == core::mem::size_of::<OsalMaliHeap>() => *out.cast::<OsalMaliHeap>() = HEAP,
        OSAL_QUERY_MALI_THREADS
            if sz == core::mem::size_of::<OsalMaliThreads>() && ANSWER_THREADS.load(Ordering::Relaxed) =>
        {
            *out.cast::<OsalMaliThreads>() = THREADS
        }
        _ => return -ENOTSUP,
    }
    0
}

/// The log lines since the last [`restart`].
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The OSAL's log hook: the library only calls it as `log("%s", line)`, so a
/// two-pointer function takes its place (the same calling convention for
/// these arguments).
unsafe extern "C" fn m_log(_fmt: *const c_char, line: *const c_char) {
    let line = core::ffi::CStr::from_ptr(line).to_string_lossy().into_owned();
    eprintln!("osal log: {line}");
    lock(&LOG).push(line);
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
    // SAFETY: see `m_log`.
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

/// One context for the whole file; the tests take turns on it.
static LOCK: Mutex<()> = Mutex::new(());
static ONCE: Once = Once::new();

/// The GL context with an 8x8 RGBA8 framebuffer object bound, made once.
fn context() -> MutexGuard<'static, ()> {
    let g = lock(&LOCK);
    ONCE.call_once(|| {
        backend::HOST_DRAW_TARGETS.store(1, Ordering::Relaxed);
        // SAFETY: static tables and one context; the lock above serialises
        // the tests.
        unsafe {
            osal_set_ops(&OSAL);
            backend::g_backend = &yakogl::mali::backend::yakogl_backend_mali;
            assert_eq!(yakogl::mali::backend::mali_init(), 0);
            yakogl::shaderc::g_shaderc = &yakogl::shaderc::online::SHC_ONLINE;
            assert!(!yakogl::gl::context::gl_context_create(8, 8).is_null());
            let (mut fb, mut rb) = (0, 0);
            glGenFramebuffers(1, &mut fb);
            glBindFramebuffer(GL_FRAMEBUFFER, fb);
            glGenRenderbuffers(1, &mut rb);
            glBindRenderbuffer(GL_RENDERBUFFER, rb);
            glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 8, 8);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_RENDERBUFFER, rb);
            assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        }
    });
    g
}

/// The back end brought up again on an OSAL that answers the thread query
/// or not, its buffers numbered from [`RESTART_BASE`] (the same addresses
/// in every run), the log and the kicks forgotten.
fn restart(threads: bool) {
    yakogl::mali::backend::mali_shutdown();
    ANSWER_THREADS.store(threads, Ordering::Relaxed);
    ALLOCS.store(RESTART_BASE, Ordering::Relaxed);
    RUN.fetch_add(1, Ordering::Relaxed);
    assert_eq!(yakogl::mali::backend::mali_init(), 0);
    lock(&LOG).clear();
    lock(&KICKS).clear();
}

/// Covers the whole target.
static FULL: [f32; 12] = [-1.0, -1.0, 0.0, 1.0, 3.0, -1.0, 0.0, 1.0, -1.0, 3.0, 0.0, 1.0];

fn compile(ty: GLenum, text: &str) -> GLuint {
    let src = CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [src.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "the shader does not compile:\n{text}");
        s
    }
}

/// A linked program of `vs` + `fs`, in use, `a_position` fed from [`FULL`].
fn program(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (compile(GL_VERTEX_SHADER, vs), compile(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls; `FULL` is static.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"a_position".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program does not link");
        glUseProgram(p);
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 0, FULL.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        p
    }
}

/// A clear, one triangle of program `p` and a finish; the draws refused
/// and the GL error.
fn frame(p: GLuint, uniforms: impl Fn(GLuint)) -> (u32, GLenum) {
    let before = backend::draws_refused();
    // SAFETY: plain GL calls.
    let e = unsafe {
        glUseProgram(p);
        uniforms(p);
        glClearColor(0.5, 0.25, 0.75, 0.4);
        glClear(GL_COLOR_BUFFER_BIT);
        while glGetError() != GL_NO_ERROR {}
        glDrawArrays(GL_TRIANGLES, 0, 3);
        glFinish();
        glGetError()
    };
    (backend::draws_refused() - before, e)
}

const VS: &str = "attribute highp vec4 a_position;\nvarying mediump vec4 v_c;\n\
                  void main() { gl_Position = a_position; v_c = a_position * 0.5 + 0.5; }\n";
const FS: &str = "precision mediump float;\nvarying mediump vec4 v_c;\nvoid main() { gl_FragColor = v_c; }\n";

/// The kicks of one run of the program of the old walks on an OSAL that
/// answers the thread query or not.
fn run_without_storage(threads: bool) -> Vec<Kick> {
    restart(threads);
    let p = program(VS, FS);
    let (refused, e) = frame(p, |_| {});
    assert_eq!((refused, e), (0, GL_NO_ERROR), "the draw of the old walks' program");
    let kicks = lock(&KICKS).clone();
    assert!(!kicks.is_empty(), "the frame was submitted");
    kicks
}

/// A program that uses no thread-local storage builds the same frames,
/// every buffer byte for byte at every kick and no buffer more, whether
/// the OSAL gives the thread counts or not.
#[test]
fn a_program_without_thread_storage_builds_the_same_frame() {
    let _g = context();
    /* a first run makes what the back end and the GL core make once and
     * keep (the comparison is of the runs after it) */
    run_without_storage(false);
    let without = run_without_storage(false);
    let with = run_without_storage(true);
    assert_eq!(with.len(), without.len(), "the kicks");
    for (k, (a, b)) in without.iter().zip(&with).enumerate() {
        assert!(a.stream == b.stream, "kick {k}: the stream differs");
        let addrs = |x: &Kick| x.buffers.iter().map(|(g, b)| (*g, b.len())).collect::<Vec<_>>();
        assert_eq!(addrs(a), addrs(b), "kick {k}: the buffers held");
        for ((gpu, x), (_, y)) in a.buffers.iter().zip(&b.buffers) {
            assert!(x == y, "kick {k}: the buffer at {gpu:#x} differs");
        }
    }
    assert!(!lock(&LOG).iter().any(|l| l.contains("thread-local storage")), "no storage is made");
}

#[cfg(feature = "mali-shader-nir")]
mod scratch {
    use super::*;
    use yakogl::mali::frame::{tls_stack_shift, tls_total_bytes, GpuThreads};
    use yakogl::mali::genxml::v10::{AddressMode, LocalStorage};

    fn fixture(ext: &str) -> String {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/mali_snir_tmpdyn")
            .join(format!("float_dyn_fs.{ext}"));
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    /// The fragment shader's bytes of thread-local storage a thread, as the
    /// shader NIR path reports them (the vertex shader uses none).
    fn fs_tls_size(vs: &str, fs: &str) -> (u32, u32) {
        use yakogl::shaderc::online::mali::snir::product;
        let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
        let mut buf = vec![0u8; 16 << 20];
        let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
        let p = product::compile_program(product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None }, &a)
            .unwrap_or_else(|e| panic!("the shader NIR path refuses the fixture: {e:?}"));
        (p.vs.info.tls_size, p.fs.info.tls_size)
    }

    /// dEQP's uniforms: the indices 0, 1, 2 and 3.
    fn indices(p: GLuint) {
        for (i, n) in [c"ui_zero", c"ui_one", c"ui_two", c"ui_three"].into_iter().enumerate() {
            // SAFETY: plain GL calls.
            unsafe { glUniform1i(glGetUniformLocation(p, n.as_ptr()), i as GLint) };
        }
    }

    /// The scratch program draws; the slot's storage is made for the T6's
    /// threads and the frame's Local Storage descriptor names it.
    #[test]
    fn a_program_with_scratch_gets_its_thread_storage() {
        let (vs, fs) = (fixture("vert"), fixture("frag"));
        let _g = context();
        let (vs_tls, fs_tls) = fs_tls_size(&vs, &fs);
        assert_eq!(vs_tls, 0, "the vertex shader uses no storage");
        assert!(fs_tls > 0, "the fixture's fragment shader keeps its array in scratch");
        restart(true);
        let p = program(&vs, &fs);
        let (refused, e) = frame(p, indices);
        let log = lock(&LOG).clone();
        assert_eq!((refused, e), (0, GL_NO_ERROR), "the scratch program's draw; log {log:?}");

        let threads = GpuThreads::of(THREADS.max_threads, THREADS.shader_present);
        assert_eq!(threads, GpuThreads { per_core: 2048, core_id_range: 19 });
        let total = tls_total_bytes(fs_tls, threads).expect("fits");
        let kicks = lock(&KICKS).clone();
        let k = kicks.last().expect("the frame was submitted");
        /* the buffer: the storage and the page it is aligned in */
        let tls: Vec<_> = k.buffers.iter().filter(|(_, b)| b.len() == total + 4096).collect();
        assert_eq!(tls.len(), 1, "one buffer of {} bytes", total + 4096);
        let base = tls[0].0.next_multiple_of(4096);
        let want = LocalStorage {
            tls_size: tls_stack_shift(fs_tls),
            tls_address_mode: AddressMode::PACKED,
            tls_base_pointer: base >> 8,
            ..Default::default()
        }
        .pack()
        .expect("packs");
        let named = k.buffers.iter().any(|(_, b)| b.windows(want.len()).any(|w| w == want));
        assert!(
            named,
            "the frame's Local Storage names the storage at {base:#x} with shift {}",
            tls_stack_shift(fs_tls)
        );
        assert!(log.iter().any(|l| l.contains("thread-local storage of")), "the storage line: {log:?}");

        /* the other slot makes its own storage once; later frames of
         * either slot keep theirs */
        assert_eq!(frame(p, indices), (0, GL_NO_ERROR));
        let n = ALLOCS.load(Ordering::Relaxed);
        for _ in 0..4 {
            assert_eq!(frame(p, indices), (0, GL_NO_ERROR));
        }
        assert_eq!(ALLOCS.load(Ordering::Relaxed), n, "each slot's storage is made once");
        let made = lock(&LOG).iter().filter(|l| l.contains("thread-local storage of")).count();
        assert_eq!(made, 2, "one storage a slot");
    }

    /// On an OSAL that gives no thread counts the draw is refused by name,
    /// never run without its storage.
    #[test]
    fn without_thread_counts_the_scratch_program_is_refused() {
        let (vs, fs) = (fixture("vert"), fixture("frag"));
        let _g = context();
        restart(false);
        let p = program(&vs, &fs);
        let (refused, _) = frame(p, indices);
        assert_eq!(refused, 1, "the draw is refused");
        let log = lock(&LOG).clone();
        assert!(log.iter().any(|l| l.contains("OSAL_QUERY_MALI_THREADS")), "the refusal names the query: {log:?}");
        restart(true);
    }
}
