// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pf_app: the pictures of [`yakogl_mali_panfrost::pictures`] drawn by
//! YakoGL on the Mali-G31, over panfrost's render node
//! ([`yakogl_mali_panfrost::osal`]), and the screen that shows them.
//! README.md, "Pictures"; `pf_app` alone prints its commands.
//!
//! `--mock` (with `run`) draws on the G31 mock OSAL: no GPU, black
//! pictures, but every shader compiled and every draw built, so the TSV
//! says which the library refuses.

use std::ffi::{c_char, c_void};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use yakogl::osal::OsalOps;
use yakogl_mali_panfrost::pictures::gl::{context, Gl};
use yakogl_mali_panfrost::pictures::run::{self, Backend, Health};
use yakogl_mali_panfrost::{instrument, mock_g31, osal, pictures_gl_api};

macro_rules! linked {
    ($(fn $name:ident($($a:ident: $t:ty),*) -> $r:ty;)*) => {
        /// The library's C entry points, by name.
        fn linked(name: &str) -> *const c_void {
            extern "C" { $(fn $name($($a: $t),*) -> $r;)* }
            match name {
                $(stringify!($name) => $name as *const c_void,)*
                _ => std::ptr::null(),
            }
        }
    };
}
pictures_gl_api!(linked);

struct YakoGl;

static MOCK: AtomicBool = AtomicBool::new(false);
static mut OPS: core::mem::MaybeUninit<OsalOps> = core::mem::MaybeUninit::uninit();

impl Backend for YakoGl {
    fn name(&self) -> &'static str {
        "pf_app"
    }

    fn open(&self, options: &[String]) -> Result<Gl, String> {
        for o in options {
            match o.as_str() {
                "--mock" => MOCK.store(true, Ordering::Relaxed),
                o => return Err(format!("unknown option {o}")),
            }
        }
        // SAFETY: once, on the one thread, before the first EGL call; the
        // copy is of a live static table, made before it is published. The
        // table's functions are the library's own.
        unsafe {
            let o = (&raw mut OPS).cast::<OsalOps>();
            let from = if MOCK.load(Ordering::Relaxed) { &mock_g31::OPS } else { &osal::OPS };
            core::ptr::copy_nonoverlapping(from, o, 1);
            instrument::install_log(&mut *o);
            yakogl::osal::osal_set_ops(o);
            instrument::install_backend();
            instrument::install_shaderc();
            let gl = Gl::load(linked)?;
            let dpy = (gl.eglGetDisplay)(std::ptr::null_mut());
            context(&gl, dpy, true)?;
            Ok(gl)
        }
    }

    fn health(&self) -> Health {
        /* of both frames: in the picture's log */
        println!("{} draws were the one before over again", yakogl::gl::draw::draw_repeats(true));
        let jobs = if MOCK.load(Ordering::Relaxed) { None } else { osal::faults() }.unwrap_or_default();
        let draws = yakogl::backend::yakogl_draws_refused();
        let shaders = instrument::SHADERS_REFUSED.load(Ordering::Relaxed);
        let backend = yakogl::mali::backend::first_refusal();
        let mut said = vec![];
        if draws + shaders > 0 {
            said.push(match instrument::take_first() {
                Some(r) => instrument::refusal_name(&r, backend),
                None => format!("draw: {}", backend.unwrap_or("(no reason kept)")),
            });
        }
        said.extend(jobs.first.clone());
        Health {
            refused: draws + shaders,
            faults: jobs.faulted,
            timeouts: jobs.stopped,
            lost: yakogl::backend::yakogl_gpu_work_lost(),
            detail: said.join("; "),
        }
    }
}

fn main() -> ExitCode {
    run::main(&YakoGl)
}
