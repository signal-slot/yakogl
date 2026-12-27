// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! pf_slint: the Slint sample's frames (examples/slint, its Rust archive) on
//! the Mali-G31, before they are an image for the Orange Pi Zero 2W: over
//! panfrost on the board under Linux, or over the G31 mock on any host, where
//! nothing is drawn but every shader is compiled and every frame's job chains
//! are built. It says what the image's memory must hold and, on the board, how
//! long a frame takes.
//!
//!     pf_slint [--mock] [--frames N] [--ppm FILE] [--stack KIB]
//!
//! The archive is slint-build.sh's (`PF_SLINT_LIB`); without it the binary only
//! says so. The windows are as the image's: three of 1024x600 in turn, each
//! with 8 guard rows. The animation's frames are spread over the sample's 22 s.
//!
//! `--stack` runs it on a thread of that much stack, as the image's main
//! thread has (examples/slint/prj.conf), where an overflow is a fault.
//!
//! The last line is `pf_slint: PASS`, `FAIL` or `ERROR <why>`; exit 0 on PASS.

use std::process::ExitCode;

#[cfg(pf_slint_linked)]
mod linked {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::ffi::{c_char, c_void, CStr};
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::time::{Duration, Instant};

    use yakogl::gl::egl::*;
    use yakogl::osal::OsalGpuMem;
    use yakogl_mali_panfrost::{mock_g31, osal};

    const W: u32 = 1024;
    const H: u32 = 600;
    /// examples/slint/src/main.c
    const GUARD_ROWS: u32 = 8;
    const WINDOWS: usize = 3;
    const SEQUENCE_MS: u64 = 22_000;

    /// A heap's bytes in use and the most there were.
    struct Meter(AtomicUsize, AtomicUsize);
    impl Meter {
        const fn new() -> Self {
            Meter(AtomicUsize::new(0), AtomicUsize::new(0))
        }
        fn add(&self, n: usize) {
            self.1.fetch_max(self.0.fetch_add(n, Relaxed) + n, Relaxed);
        }
        fn sub(&self, n: usize) {
            self.0.fetch_sub(n, Relaxed);
        }
        /// The most in use counts from here on; what is in use now.
        fn restart(&self) -> usize {
            let now = self.0.load(Relaxed);
            self.1.store(now, Relaxed);
            now
        }
        fn peak_kib(&self) -> usize {
            self.1.load(Relaxed).div_ceil(1024)
        }
    }
    /// This program's own Rust allocations: the library's (the image's C
    /// heap), with the runner's and the mock's.
    static LIB: Meter = Meter::new();
    /// Slint's and FemtoVG's: the image's UI heap.
    static UI: Meter = Meter::new();

    struct Counted;
    // SAFETY: the system's allocator, unchanged.
    unsafe impl GlobalAlloc for Counted {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            LIB.add(l.size());
            // SAFETY: the caller's contract.
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            LIB.sub(l.size());
            // SAFETY: the caller's contract.
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static HEAP: Counted = Counted;

    /* what the archive takes from main.c and the kernel */

    /// A block with its layout before it, for the free that gets no size.
    #[no_mangle]
    extern "C" fn slint_heap_alloc(align: usize, size: usize) -> *mut c_void {
        let head = align.max(16);
        let Ok(l) = Layout::from_size_align(size + head, head) else { return null_mut() };
        // SAFETY: a layout of more than 0 bytes; the header lies before the
        // block and is as large as its alignment.
        unsafe {
            let p = System.alloc(l);
            if p.is_null() {
                return null_mut();
            }
            UI.add(size);
            let b = p.add(head);
            b.cast::<[usize; 2]>().sub(1).write([l.size(), head]);
            b.cast()
        }
    }

    #[no_mangle]
    unsafe extern "C" fn slint_heap_free(p: *mut c_void) {
        // SAFETY: a block of `slint_heap_alloc`, with its header before it.
        unsafe {
            let [size, head] = p.cast::<[usize; 2]>().sub(1).read();
            UI.sub(size - head);
            System.dealloc(p.cast::<u8>().sub(head), Layout::from_size_align_unchecked(size, head));
        }
    }

    /// The archive's only calls are `printk("%s\n", line)`; a pointer after
    /// the format is passed as a named one is on both hosts.
    #[no_mangle]
    unsafe extern "C" fn printk(_fmt: *const c_char, line: *const c_char) {
        // SAFETY: the archive's NUL-terminated line.
        println!("{}", unsafe { CStr::from_ptr(line) }.to_string_lossy());
    }

    /// capi/assemble.cmake's name for the personality; nothing unwinds
    /// through the archive (panic = "abort").
    #[no_mangle]
    extern "C" fn yakogl_rust_eh_personality() {
        std::process::abort();
    }

    type GetProc = unsafe extern "C" fn(*const c_char) -> *const c_void;
    #[link(name = "pf_slint_sample", kind = "static")]
    extern "C" {
        fn slint_sample_first_frame(get_proc: GetProc, w: u32, h: u32) -> i32;
        fn slint_sample_animate_frame(get_proc: GetProc, w: u32, h: u32, t_ms: u32, frame: u32) -> i32;
    }

    /// The links, each a program's compile on this GPU: how many, the longest
    /// in us, and the most of this program's heap one took beyond what was in
    /// use before it (the image's C heap; the first link's also has the
    /// scratch region the OSAL lends, so it is not counted).
    static LINKS: AtomicUsize = AtomicUsize::new(0);
    static LINK_US: AtomicUsize = AtomicUsize::new(0);
    static LINK_HEAP: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "C" fn link_program(program: u32) {
        let before = LIB.restart();
        let t = Instant::now();
        // SAFETY: GL's own entry point and the caller's program.
        unsafe {
            let link: unsafe extern "C" fn(u32) = std::mem::transmute(eglGetProcAddress(c"glLinkProgram".as_ptr()));
            link(program);
        }
        LINK_US.fetch_max(t.elapsed().as_micros() as usize, Relaxed);
        if LINKS.fetch_add(1, Relaxed) > 0 {
            LINK_HEAP.fetch_max(LIB.1.load(Relaxed) - before, Relaxed);
        }
    }

    /// The vertices of the frame being drawn, and the most a frame had: what
    /// the tiler's heap holds follows them.
    static VERTICES: Meter = Meter::new();

    unsafe extern "C" fn draw_arrays(mode: u32, first: i32, count: i32) {
        VERTICES.add(count.max(0) as usize);
        // SAFETY: GL's own entry point and the caller's arguments.
        unsafe {
            let draw: unsafe extern "C" fn(u32, i32, i32) =
                std::mem::transmute(eglGetProcAddress(c"glDrawArrays".as_ptr()));
            draw(mode, first, count);
        }
    }

    unsafe extern "C" fn get_proc(name: *const c_char) -> *const c_void {
        // SAFETY: the archive's NUL-terminated name.
        unsafe {
            if CStr::from_ptr(name) == c"glLinkProgram" {
                return link_program as *const c_void;
            }
            if CStr::from_ptr(name) == c"glDrawArrays" {
                return draw_arrays as *const c_void;
            }
            std::mem::transmute(eglGetProcAddress(name))
        }
    }

    struct Args {
        mock: bool,
        frames: u32,
        ppm: Option<String>,
        stack: Option<usize>,
    }

    fn args() -> Result<Args, String> {
        let (mut mock, mut frames, mut ppm, mut stack) = (false, 300, None, None);
        let mut a = std::env::args().skip(1);
        while let Some(k) = a.next() {
            match k.as_str() {
                "--mock" => mock = true,
                "--frames" => frames = a.next().and_then(|v| v.parse().ok()).ok_or("--frames takes a number")?,
                "--stack" => {
                    stack = Some(a.next().and_then(|v| v.parse::<usize>().ok()).ok_or("--stack takes a number")? * 1024)
                }
                "--ppm" => ppm = Some(a.next().ok_or("--ppm takes a file")?),
                _ => return Err(format!("unknown argument {k}")),
            }
        }
        Ok(Args { mock, frames, ppm, stack })
    }

    fn egl(what: &str, ok: bool) -> Result<(), String> {
        // SAFETY: no arguments.
        if ok {
            Ok(())
        } else {
            Err(format!("{what}: EGL error {:#x}", unsafe { eglGetError() }))
        }
    }

    fn ppm_of(w: &OsalGpuMem) -> Vec<u8> {
        // SAFETY: the window's memory, still allocated.
        let px = unsafe { std::slice::from_raw_parts(w.cpu.cast_const().cast::<u8>(), (W * H * 4) as usize) };
        let mut out = format!("P6\n{W} {H}\n255\n").into_bytes();
        out.extend(px.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
        out
    }

    pub fn run() -> Result<bool, String> {
        let a = args()?;
        match a.stack {
            None => frames(a),
            Some(n) => std::thread::Builder::new()
                .stack_size(n)
                .spawn(move || frames(a))
                .map_err(|e| e.to_string())?
                .join()
                .map_err(|_| "a panic".to_string())?,
        }
    }

    fn frames(a: Args) -> Result<bool, String> {
        const RGBA8_STENCIL: [i32; 15] = [
            0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3026, 8, /* R G B A S */
            0x3033, 4, 0x3040, 4, 0x3038, /* a window, ES 2 */
        ];
        const SINGLE_BUFFER: [i32; 3] = [0x3086, 0x3085, 0x3038];
        const ES2: [i32; 3] = [0x3098, 2, 0x3038];
        let Args { mock, frames, ppm, .. } = a;
        if mock {
            mock_g31::install();
        } else {
            osal::install();
        }
        println!("pf_slint: build {}, {}", env!("YAKOGL_MALI_PANFROST_BUILD"), if mock { "mock" } else { "panfrost" });

        // SAFETY: EGL's and the OSAL's entry points as include/ says, the
        // archive's as examples/slint/src/main.c calls them, one thread.
        unsafe {
            let dpy = eglGetDisplay(null_mut());
            egl("eglInitialize", eglInitialize(dpy, null_mut(), null_mut()) != 0)?;
            let alloc = yakogl::osal::ops().and_then(|o| o.gpu_alloc).ok_or("the OSAL has no gpu_alloc")?;
            let bytes = (W * (H + GUARD_ROWS) * 4) as usize;
            let mut mem = [OsalGpuMem::ZERO; WINDOWS];
            let mut surf = [null_mut(); WINDOWS];
            let (mut cfg, mut n) = (null_mut(), 0);
            egl("eglChooseConfig", eglChooseConfig(dpy, RGBA8_STENCIL.as_ptr(), &mut cfg, 1, &mut n) != 0 && n == 1)?;
            for (m, s) in mem.iter_mut().zip(&mut surf) {
                let rc = alloc(0, bytes, 0, m);
                if rc != 0 {
                    return Err(format!("a window's {bytes} bytes: {rc}"));
                }
                let mut win = GlesNativeWindow {
                    phys: m.phys,
                    width: W,
                    height: H,
                    stride_bytes: W * 4,
                    format: GLES_NATIVE_FORMAT_RGBA8888,
                };
                *s = eglCreateWindowSurface(dpy, cfg, (&raw mut win).cast(), SINGLE_BUFFER.as_ptr());
                egl("eglCreateWindowSurface", !s.is_null())?;
            }
            let ctx = eglCreateContext(dpy, cfg, null_mut(), ES2.as_ptr());
            egl("eglCreateContext", !ctx.is_null())?;
            egl("eglMakeCurrent", eglMakeCurrent(dpy, surf[0], surf[0], ctx) != 0)?;

            let gl_error: unsafe extern "C" fn() -> u32 =
                std::mem::transmute(eglGetProcAddress(c"glGetError".as_ptr()));
            let (mut failed, mut errors) = (0u32, 0u32);
            let mut done = |rc: i32, s| {
                failed += u32::from(rc != 0);
                failed += u32::from(eglSwapBuffers(dpy, s) == 0);
                errors += u32::from(gl_error() != 0);
                VERTICES.0.store(0, Relaxed);
            };
            /* examples/slint/src/main.c's `clear_first` */
            let clear_first = || {
                yakogl::gl::state::glClearColor(0.0, 0.0, 0.0, 1.0);
                yakogl::gl::state::glClear(0x4000); /* GL_COLOR_BUFFER_BIT */
            };
            let t = Instant::now();
            clear_first();
            let rc = slint_sample_first_frame(get_proc, W, H);
            done(rc, surf[0]);
            let first = t.elapsed();
            println!(
                "pf_slint: the first frame: {} ms, in it {} programs' links, the longest {} us",
                first.as_millis(),
                LINKS.load(Relaxed),
                LINK_US.load(Relaxed)
            );
            let (mut total, mut worst) = (Duration::ZERO, Duration::ZERO);
            for i in 0..frames {
                let s = surf[(i as usize + 1) % WINDOWS];
                let t = Instant::now();
                egl("eglMakeCurrent", eglMakeCurrent(dpy, s, s, ctx) != 0)?;
                let at = (u64::from(i) * SEQUENCE_MS / u64::from(frames)) as u32;
                clear_first();
                let rc = slint_sample_animate_frame(get_proc, W, H, at, 2 + i);
                done(rc, s);
                total += t.elapsed();
                worst = worst.max(t.elapsed());
            }
            println!(
                "pf_slint: {frames} frames, {} us each, the worst {} us{}",
                total.as_micros() / u128::from(frames.max(1)),
                worst.as_micros(),
                if mock { " (this host's CPU, no GPU)" } else { " (CPU and GPU, no display)" }
            );
            let (lost, refused) = (yakogl::backend::yakogl_gpu_work_lost(), yakogl::backend::yakogl_draws_refused());
            println!(
                "pf_slint: {failed} frames failed, {errors} with a GL error, {refused} draws refused, {lost} kicks lost"
            );
            use yakogl::shaderc::online::store;
            println!(
                "pf_slint: most in use: compile scratch {} KiB, shader store {} KiB, heap of one link {} KiB, UI heap {} KiB",
                store::scratch_peak().div_ceil(1024),
                store::keep_used().div_ceil(1024),
                LINK_HEAP.load(Relaxed).div_ceil(1024),
                UI.peak_kib()
            );
            if mock {
                mock_g31::with(|m| {
                    println!("pf_slint: at most {} vertices a frame", VERTICES.1.load(Relaxed));
                    println!(
                        "pf_slint: {} kicks; most GPU memory in use {} KiB, {} KiB of it the windows",
                        m.kicks.len(),
                        m.peak.div_ceil(1024),
                        WINDOWS * bytes.next_multiple_of(4096) / 1024
                    );
                });
            }
            if let Some(path) = ppm {
                std::fs::write(&path, ppm_of(&mem[frames as usize % WINDOWS])).map_err(|e| format!("{path}: {e}"))?;
            }
            Ok(failed == 0 && errors == 0 && refused == 0 && lost == 0)
        }
    }
}

#[cfg(not(pf_slint_linked))]
mod linked {
    pub fn run() -> Result<bool, String> {
        Err("built without the Slint sample (PF_SLINT_LIB, tools/mali/panfrost/slint-build.sh)".into())
    }
}

fn main() -> ExitCode {
    let (word, code) = match linked::run() {
        Ok(true) => ("PASS".into(), ExitCode::SUCCESS),
        Ok(false) => ("FAIL".into(), ExitCode::FAILURE),
        Err(e) => (format!("ERROR {e}"), ExitCode::FAILURE),
    };
    println!("pf_slint: {word}");
    code
}
