// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GL program of the Orange Pi Zero 2W's Zephyr image `opi_gl_tri`
//! (tools/probes/orangepi_zero2w/opi_gl_tri/src/gl_scene.c, compiled by
//! build.rs) over whatever OSAL is installed: the panfrost one on the board
//! under Linux (`pf_opi_gl`), the mock on the host (tests/opi_gl.rs). The
//! window is a buffer of the OSAL's, in place of the display's.

use std::ffi::{c_char, CStr};
use std::ptr::null_mut;
use std::sync::OnceLock;
use std::time::Instant;

use yakogl::gl::egl::{
    eglGetDisplay, eglInitialize, GlesNativeWindow, GLES_NATIVE_FORMAT_RGBA8888, GLES_NATIVE_WINDOW_SCANOUT,
};
use yakogl::osal::OsalGpuMem;

pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
pub const BYTES: usize = (WIDTH * HEIGHT * 4) as usize;

/// `struct gl_scene_host` (gl_scene.h).
#[repr(C)]
struct Host {
    step: extern "C" fn(u32),
    line: extern "C" fn(*const c_char),
    now_us: extern "C" fn() -> u64,
}

extern "C" {
    fn gl_scene_run(win: *const GlesNativeWindow, h: *const Host) -> i32;
    fn gl_scene_check(px: *const u8, crc: *mut u32, h: *const Host) -> u32;
}

extern "C" fn line(text: *const c_char) {
    // SAFETY: gl_scene.c gives a NUL-terminated line.
    println!("opi_gl: {}", unsafe { CStr::from_ptr(text) }.to_string_lossy());
}

extern "C" fn now_us() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// A step of the program that is told to nobody.
pub extern "C" fn quiet(_: u32) {}

/// The frame drawn, and its window.
pub struct Drawn {
    /// 0, or the step of gl_scene.h that failed.
    pub step: i32,
    pub window: OsalGpuMem,
}

/// The program run into a window of the installed OSAL's memory, zeroed;
/// `step` is told each step of gl_scene.h before it runs.
pub fn run(step: extern "C" fn(u32)) -> Result<Drawn, String> {
    // SAFETY: EGL calls with no out-parameters; the OSAL's ops are the
    // installed table's, called as include/gles_osal.h says.
    unsafe {
        if eglInitialize(eglGetDisplay(null_mut()), null_mut(), null_mut()) == 0 {
            return Err("eglInitialize".into());
        }
        let alloc = yakogl::osal::ops().and_then(|o| o.gpu_alloc).ok_or("the OSAL has no gpu_alloc")?;
        let mut window = OsalGpuMem::ZERO;
        let rc = alloc(0, BYTES, 0, &mut window);
        if rc != 0 {
            return Err(format!("the window's {BYTES} bytes: {rc}"));
        }
        window.cpu.cast::<u8>().write_bytes(0, BYTES);
        let win = GlesNativeWindow {
            phys: window.phys,
            width: WIDTH,
            height: HEIGHT,
            stride_bytes: WIDTH * 4,
            format: GLES_NATIVE_FORMAT_RGBA8888 | GLES_NATIVE_WINDOW_SCANOUT,
        };
        Ok(Drawn { step: gl_scene_run(&win, &Host { step, line, now_us }), window })
    }
}

/// The picture's check: the points that are wrong, and the CRC-32.
pub fn check(d: &Drawn) -> (u32, u32) {
    let mut crc = 0;
    // SAFETY: the window is BYTES of the OSAL's memory, still allocated.
    let wrong =
        unsafe { gl_scene_check(d.window.cpu.cast_const().cast(), &mut crc, &Host { step: quiet, line, now_us }) };
    (wrong, crc)
}

/// The window's bytes, the screen's top line first.
pub fn pixels(d: &Drawn) -> Vec<u8> {
    let p: *const u8 = d.window.cpu.cast_const().cast();
    if p.is_null() {
        return Vec::new();
    }
    // SAFETY: as in `check`.
    unsafe { std::slice::from_raw_parts(p, BYTES) }.to_vec()
}
