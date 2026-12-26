// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The refusal instrument of a dEQP run on a Mali, whatever the kernel
//! driver: what the library refused (draws, shaders, programs), by name and
//! whole, and the draws it recorded. Two programs take it: this crate's
//! libGLESv2.so.2 over panthor (the NanoPC-T6) and `pf_deqp` over panfrost
//! (tools/mali/panfrost, the Orange Pi Zero 2W), which includes this file as
//! its module `instrument` (`#[path]`), so the two count and name refusals
//! the same way.
//!
//! It touches no table of the library itself: [`install_backend`] and
//! [`install_shaderc`] point `g_backend` and `g_shaderc` at bitwise copies
//! with a few entries wrapped (the backend's `draw`, the shader back end's
//! `compile`, `link` and `compile_vs_linked`), and [`install_log`] wraps the
//! `log` entry of an OSAL table the caller is about to install. Every other
//! entry is the original.

use core::ffi::c_char;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use yakogl::backend::{GlesDraw, YakoglBackend};
use yakogl::osal::OsalOps;
use yakogl::shaderc::{ShcAttribMap, ShcBackend, ShcShader};

/// The log the wrapped compiles write into: far past the GL core's 256
/// bytes, so a refusal's name is whole (panthor-gltest's FULL_LOG).
pub const FULL_LOG: usize = 8192;

/* ---- the counts ---------------------------------------------------------- */

/// Draws the backend recorded (`draw` returned 0 with vertices to draw).
pub static DRAWS: AtomicU64 = AtomicU64::new(0);
/// Shaders and programs the shader back end refused (`-ENOTSUP`, the
/// compiler's "not lowered yet": a real compile error is `-EINVAL`).
pub static SHADERS_REFUSED: AtomicU32 = AtomicU32::new(0);

/// The first refusal, by kind, with its name whole where the library has
/// it whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A refused draw: the reason of the library's "a draw was refused"
    /// line, which the OSAL's log line limit may have cut.
    Draw(String),
    /// A shader the compiler refused: its log.
    Compile(String),
    /// A program the compiler refused at link: its log.
    Link(String),
}

/// The first refusal since the process started or since the last
/// [`take_first`].
pub static FIRST: Mutex<Option<Refusal>> = Mutex::new(None);

/// Keep `r` if it is the first refusal (of the process, or since the last
/// [`take_first`]).
pub fn note_first(r: Refusal) {
    let mut g = FIRST.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(r);
    }
}

/// The first refusal kept so far, and start over (`pf_deqp`: one per case).
pub fn take_first() -> Option<Refusal> {
    FIRST.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// One line of text: every run of whitespace (a multi-line compiler log)
/// becomes one space.
pub fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name a refusal is printed as: the gl_test sweep's histogram words
/// (`draw: `, `compile: `, `link: ` and the whole string). A draw's reason
/// from the log line is replaced by the Mali backend's own string when that
/// is the same reason whole (the log line cut it).
pub fn refusal_name(r: &Refusal, backend_whole: Option<&str>) -> String {
    match r {
        Refusal::Draw(why) => {
            let why = match backend_whole {
                Some(w) if w.starts_with(why.as_str()) => w,
                _ => why.as_str(),
            };
            format!("draw: {}", one_line(why))
        }
        Refusal::Compile(log) => format!("compile: {}", one_line(log)),
        Refusal::Link(log) => format!("link: {}", one_line(log)),
    }
}

/// The reason in the library's first-refused-draw line
/// (src/core/backend.rs `note_draw_refused`), as the OSAL's log hook gets it.
pub fn draw_refusal_of_log(line: &str) -> Option<&str> {
    let r = line.strip_prefix("yakogl: a draw was refused: ")?;
    Some(r.rsplit_once(" (key ").map_or(r, |(w, _)| w))
}

/* ---- the OSAL's log hook ------------------------------------------------- */

type LogFn = unsafe extern "C" fn(*const c_char, ...);
static INNER_LOG: OnceLock<LogFn> = OnceLock::new();

/// The log hook (the two arguments `osal::log_str` passes, `"%s"` and the
/// line): the first refused draw's reason is kept, then the line goes to the
/// OSAL's own hook as it came.
extern "C" fn m_log(fmt: *const c_char, line: *const c_char) {
    if !line.is_null() {
        // SAFETY: osal::log_str passes a NUL-terminated line.
        let s = unsafe { std::ffi::CStr::from_ptr(line) }.to_string_lossy();
        if let Some(why) = draw_refusal_of_log(&s) {
            note_first(Refusal::Draw(why.to_string()));
        }
    }
    if let Some(f) = INNER_LOG.get() {
        // SAFETY: the OSAL's variadic hook with the arguments it takes.
        unsafe { f(fmt, line) };
    }
}

/* `log` is a C variadic function, which stable Rust cannot define: the hook
 * is a one-instruction trampoline to m_log, as the panthor OSAL's own
 * (tools/mali/panthor/src/osal.rs, which says why that is ABI-correct on
 * AArch64 AAPCS64 and x86-64 System V). */
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
core::arch::global_asm!(
    ".pushsection .text.yakogl_mali_gles_log,\"ax\",%progbits",
    ".globl yakogl_mali_gles_log",
    ".hidden yakogl_mali_gles_log",
    ".type yakogl_mali_gles_log,%function",
    "yakogl_mali_gles_log:",
    "b {log}",
    ".size yakogl_mali_gles_log, . - yakogl_mali_gles_log",
    ".popsection",
    log = sym m_log,
);
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
core::arch::global_asm!(
    ".pushsection .text.yakogl_mali_gles_log,\"ax\",@progbits",
    ".globl yakogl_mali_gles_log",
    ".hidden yakogl_mali_gles_log",
    ".type yakogl_mali_gles_log,@function",
    "yakogl_mali_gles_log:",
    "jmp {log}",
    ".size yakogl_mali_gles_log, . - yakogl_mali_gles_log",
    ".popsection",
    log = sym m_log,
);

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
extern "C" {
    fn yakogl_mali_gles_log(fmt: *const c_char, ...);
}

#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64")))]
const LOG: Option<LogFn> = Some(yakogl_mali_gles_log);
#[cfg(not(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "aarch64"))))]
const LOG: Option<LogFn> = None;

/// Wrap `o.log` (an OSAL table not installed yet): the first refused draw's
/// reason is kept on its way to the OSAL's own hook. A table with no hook
/// stays without one.
pub fn install_log(o: &mut OsalOps) {
    if let Some(f) = o.log {
        let _ = INNER_LOG.set(f);
        o.log = LOG;
    }
}

/* ---- the backend: draw wrapped ------------------------------------------- */

type DrawFn = unsafe extern "C" fn(*const GlesDraw) -> i32;
static INNER_DRAW: OnceLock<DrawFn> = OnceLock::new();

unsafe extern "C" fn w_draw(d: *const GlesDraw) -> i32 {
    let Some(f) = INNER_DRAW.get() else {
        return -libc::ENODEV;
    };
    // SAFETY: the backend's draw with the caller's table.
    let rc = unsafe { f(d) };
    // SAFETY: `d` is the caller's valid table (the backend just read it).
    if rc == 0 && !d.is_null() && unsafe { (*d).index_count } > 0 {
        DRAWS.fetch_add(1, Ordering::Relaxed);
    }
    rc
}

/* ---- the shader back end: compile, link, compile_vs_linked wrapped ------- */

/// The wrapped entries of the shader back end this build had.
#[derive(Clone, Copy)]
struct Shaders {
    compile: Option<unsafe extern "C" fn(u32, *const c_char, *mut ShcShader, *mut c_char, usize) -> i32>,
    link: Option<unsafe extern "C" fn(*const ShcShader, *mut ShcShader, *mut c_char, usize) -> i32>,
    compile_vs_linked: Option<
        unsafe extern "C" fn(
            *const c_char,
            *const ShcAttribMap,
            *const ShcShader,
            *mut ShcShader,
            *mut c_char,
            usize,
        ) -> i32,
    >,
}

static INNER_SHADERS: OnceLock<Shaders> = OnceLock::new();

/// Run `f` with a log of [`FULL_LOG`] bytes, hand the caller its own
/// (`log`, `log_sz`: NUL-terminated, cut as the back end would cut it), and
/// keep the whole log as the first refusal when `f` refused (`-ENOTSUP`).
///
/// # Safety
///
/// `log` is null or valid for `log_sz` bytes.
pub unsafe fn with_full_log(
    log: *mut c_char,
    log_sz: usize,
    kind: fn(String) -> Refusal,
    f: impl FnOnce(*mut c_char, usize) -> i32,
) -> i32 {
    let mut full = vec![0u8; FULL_LOG];
    let rc = f(full.as_mut_ptr().cast(), FULL_LOG);
    let n = full.iter().position(|&b| b == 0).unwrap_or(FULL_LOG);
    if !log.is_null() && log_sz > 0 {
        let k = n.min(log_sz - 1);
        // SAFETY: `k + 1 <= log_sz` bytes of the caller's buffer.
        unsafe {
            core::ptr::copy_nonoverlapping(full.as_ptr(), log.cast::<u8>(), k);
            *log.add(k) = 0;
        }
    }
    if rc == -yakogl::util::ENOTSUP {
        SHADERS_REFUSED.fetch_add(1, Ordering::Relaxed);
        note_first(kind(String::from_utf8_lossy(&full[..n]).into_owned()));
    }
    rc
}

unsafe extern "C" fn w_compile(
    stage: u32,
    glsl: *const c_char,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    let Some(f) = INNER_SHADERS.get().and_then(|s| s.compile) else {
        return -libc::ENODEV;
    };
    // SAFETY: the back end's compile with the caller's arguments and a log
    // of the size given; the caller's log is its own contract.
    unsafe { with_full_log(log, log_sz, Refusal::Compile, |l, n| f(stage, glsl, out, l, n)) }
}

unsafe extern "C" fn w_link(vs: *const ShcShader, fs: *mut ShcShader, log: *mut c_char, log_sz: usize) -> i32 {
    let Some(f) = INNER_SHADERS.get().and_then(|s| s.link) else {
        return -libc::ENODEV;
    };
    // SAFETY: as w_compile.
    unsafe { with_full_log(log, log_sz, Refusal::Link, |l, n| f(vs, fs, l, n)) }
}

unsafe extern "C" fn w_compile_vs_linked(
    glsl: *const c_char,
    map: *const ShcAttribMap,
    fs: *const ShcShader,
    out: *mut ShcShader,
    log: *mut c_char,
    log_sz: usize,
) -> i32 {
    let Some(f) = INNER_SHADERS.get().and_then(|s| s.compile_vs_linked) else {
        return -libc::ENODEV;
    };
    // SAFETY: as w_compile.
    unsafe { with_full_log(log, log_sz, Refusal::Link, |l, n| f(glsl, map, fs, out, l, n)) }
}

/* ---- installation -------------------------------------------------------- */

/* The copies the library's pointers are moved to. Bitwise copies of the
 * originals (they are plain tables of pointers), so an entry added to a
 * table later is carried over without this module naming it. */
static mut BACKEND_OUT: core::mem::MaybeUninit<YakoglBackend> = core::mem::MaybeUninit::uninit();
static mut SHADERC_OUT: core::mem::MaybeUninit<ShcBackend> = core::mem::MaybeUninit::uninit();

/// Point `g_backend` at a copy with `draw` wrapped (the draws counted).
///
/// # Safety
///
/// Single-threaded, before any GL or EGL call, at most once.
pub unsafe fn install_backend() {
    // SAFETY: the caller's contract; the copy is of the live static table,
    // made before the pointer to it is published.
    unsafe {
        let b = yakogl::backend::g_backend;
        if !b.is_null() {
            let c = (&raw mut BACKEND_OUT).cast::<YakoglBackend>();
            core::ptr::copy_nonoverlapping(b, c, 1);
            if let Some(d) = (*c).draw {
                let _ = INNER_DRAW.set(d);
                (*c).draw = Some(w_draw);
            }
            yakogl::backend::g_backend = c;
        }
    }
}

/// Point `g_shaderc` at a copy with `compile`, `link` and
/// `compile_vs_linked` wrapped (the refusals counted and kept whole).
///
/// # Safety
///
/// As [`install_backend`].
pub unsafe fn install_shaderc() {
    // SAFETY: as install_backend. backend() installs the in-process
    // compiler first (once).
    unsafe {
        if let Some(s) = yakogl::shaderc::backend() {
            let c = (&raw mut SHADERC_OUT).cast::<ShcBackend>();
            core::ptr::copy_nonoverlapping(s, c, 1);
            let _ =
                INNER_SHADERS.set(Shaders { compile: s.compile, link: s.link, compile_vs_linked: s.compile_vs_linked });
            if s.compile.is_some() {
                (*c).compile = Some(w_compile);
            }
            if s.link.is_some() {
                (*c).link = Some(w_link);
            }
            if s.compile_vs_linked.is_some() {
                (*c).compile_vs_linked = Some(w_compile_vs_linked);
            }
            yakogl::shaderc::g_shaderc = c;
        }
    }
}
