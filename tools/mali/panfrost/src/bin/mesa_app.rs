// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! mesa_app: the pictures of [`yakogl_mali_panfrost::pictures`] drawn by the
//! system's EGL and GL ES (Mesa), as pf_app draws them with YakoGL: the same
//! scenes, the same bytes. libEGL.so.1 and libGLESv2.so.2 are loaded at run
//! time, so nothing of Mesa's is needed to build it; it must be linked
//! dynamically (not crt-static). README.md, "Pictures".
//!
//! `--device /dev/dri/renderD128` (with `run`) opens that node through GBM
//! (libgbm.so.1); without it Mesa's surfaceless platform picks the GPU. The
//! first line and `run.txt` say what drew: a GL_RENDERER of `llvmpipe` is
//! the CPU, not the Mali.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::os::fd::IntoRawFd;
use std::process::ExitCode;
use yakogl_mali_panfrost::pictures::gl::{context, Gl};
use yakogl_mali_panfrost::pictures::run::{self, Backend};

const SURFACELESS: u32 = 0x31dd;
const GBM: u32 = 0x31d7;

fn library(name: &CStr) -> Result<*mut c_void, String> {
    // SAFETY: a NUL-terminated name; the library stays loaded.
    unsafe {
        let l = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL);
        if l.is_null() {
            return Err(CStr::from_ptr(libc::dlerror()).to_string_lossy().into_owned());
        }
        Ok(l)
    }
}

fn symbol(l: *mut c_void, name: &str) -> *mut c_void {
    let c = CString::new(name).expect("a name without NUL");
    // SAFETY: a loaded library and a NUL-terminated name.
    unsafe { libc::dlsym(l, c.as_ptr()) }
}

struct Mesa;

impl Backend for Mesa {
    fn name(&self) -> &'static str {
        "mesa_app"
    }

    fn open(&self, options: &[String]) -> Result<Gl, String> {
        let mut device = None;
        for o in options {
            match o.strip_prefix("--device=") {
                Some(d) => device = Some(d),
                None => return Err(format!("unknown option {o}")),
            }
        }
        let (egl, gles) = (library(c"libEGL.so.1")?, library(c"libGLESv2.so.2")?);
        let get = symbol(egl, "eglGetProcAddress");
        if get.is_null() {
            return Err("libEGL has no eglGetProcAddress".into());
        }
        // SAFETY: each symbol is the C function of its name in the system's
        // libraries, called with the types EGL 1.4, EGL_EXT_platform_base
        // and gbm.h give it.
        unsafe {
            let get: unsafe extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(get);
            let gl = Gl::load(|n| symbol(if n.starts_with("egl") { egl } else { gles }, n))?;
            let platform = get(c"eglGetPlatformDisplayEXT".as_ptr());
            if platform.is_null() {
                return Err("no eglGetPlatformDisplayEXT".into());
            }
            let platform: unsafe extern "C" fn(u32, *mut c_void, *const i32) -> *mut c_void =
                std::mem::transmute(platform);
            let dpy = match device {
                None => platform(SURFACELESS, std::ptr::null_mut(), std::ptr::null()),
                Some(d) => {
                    let gbm = library(c"libgbm.so.1")?;
                    let make = symbol(gbm, "gbm_create_device");
                    if make.is_null() {
                        return Err("libgbm has no gbm_create_device".into());
                    }
                    let make: unsafe extern "C" fn(c_int) -> *mut c_void = std::mem::transmute(make);
                    let f = std::fs::OpenOptions::new().read(true).write(true).open(d);
                    let dev = make(f.map_err(|e| format!("{d}: {e}"))?.into_raw_fd());
                    if dev.is_null() {
                        return Err(format!("gbm_create_device({d}) failed"));
                    }
                    platform(GBM, dev, std::ptr::null())
                }
            };
            context(&gl, dpy, false)?;
            Ok(gl)
        }
    }
}

fn main() -> ExitCode {
    run::main(&Mesa)
}
