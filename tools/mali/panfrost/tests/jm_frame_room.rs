// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A frame that its draws have filled can still be ended: the draws leave
//! room for the descriptors and the shaders its end takes
//! (src/mali/backend_jm.rs `END_DESC_BYTES`, `END_CODE_BYTES`). Before, a frame
//! was split only when a draw did not fit, and when less was left than the
//! end needs, every draw of the frame was lost and glDraw* gave
//! GL_OUT_OF_MEMORY. How much is left depends on the sizes of the draws
//! before, so the frames here are filled from different places.
//!
//! The draw that does not fit goes into the next frame and leaves nothing in
//! this one: each kick's vertex/tiler chain is walked and holds the jobs of
//! the draws the frame took, ends, and has no job in what the frame's end
//! wrote.
//!
//! `cargo test -p yakogl-mali-panfrost --test jm_frame_room`, with and
//! without `--features report-es2`

use std::ffi::CString;
use std::ptr::{null, null_mut};

use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawArrays;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::{glCompileShader, glCreateShader, glDeleteShader, glShaderSource};
use yakogl::gl::state::*;
use yakogl::mali::genxml::v7::{Draw, FragmentJob, FragmentJobPayload, FramebufferParameters, JobType};
use yakogl_mali_panfrost::mock_g31;

/// The `N` bytes at the GPU address `at`.
fn bytes_at<const N: usize>(at: u64) -> [u8; N] {
    mock_g31::with(|m| {
        let (gpu, mem, _) = m
            .bufs
            .iter()
            .find(|(gpu, mem, _)| at >= *gpu && at - gpu + N as u64 <= mem.len() as u64)
            .unwrap_or_else(|| panic!("no buffer holds {N} bytes at {at:#x}"));
        mem[(at - gpu) as usize..][..N].try_into().unwrap()
    })
}

/// Where the last kick's frame end began to write its descriptors: at the
/// rectangle of its preloads, which it allocates first, or at its
/// framebuffer descriptor when it loads nothing. The arena only goes up.
fn frame_end_start() -> u64 {
    let job = mock_g31::with(|m| m.kicks.last().expect("a kick").fragment);
    let payload = bytes_at(job + FragmentJob::PAYLOAD_OFFSET as u64);
    /* the address's low bits are the descriptor's tag */
    let fbd = FragmentJobPayload::unpack(&payload).unwrap().framebuffer & !63;
    let dcds = FramebufferParameters::unpack(&bytes_at(fbd)).unwrap().frame_shader_dcds;
    if dcds == 0 {
        return fbd;
    }
    /* the colour preload's, which every frame that loads has here */
    Draw::unpack(&bytes_at(dcds)).unwrap().position
}

/// Walks the last kick's vertex/tiler chain, which the frame's `draws` draws
/// made: the jobs are numbered 1, 2, 3..., each is a vertex, tiler or IDVS
/// job, one tiling job a draw, the last one's `Next` is 0, and each lies
/// below what the frame's end wrote. A job of a refused draw breaks one of
/// these.
fn walk_chain(draws: usize, what: &str) {
    let mut at = mock_g31::with(|m| m.kicks.last().expect("a kick").vertex_tiler);
    let (mut index, mut tiling) = (0, 0);
    let end = frame_end_start();
    while at != 0 {
        assert!(at < end, "{what}: the job at {at:#x} is in the frame end's part, from {end:#x}");
        let h: [u8; 32] = bytes_at(at);
        index += 1;
        assert_eq!(u16::from_le_bytes([h[18], h[19]]), index, "{what}: the job at {at:#x}");
        let kind = JobType(u32::from(h[16] >> 1));
        assert!(
            [JobType::VERTEX, JobType::TILER, JobType::INDEXED_VERTEX].contains(&kind),
            "{what}: job {index} of type {}",
            kind.0
        );
        tiling += usize::from(kind != JobType::VERTEX);
        at = u64::from_le_bytes(h[24..].try_into().unwrap());
    }
    assert_eq!(tiling, draws, "{what}: tiling jobs, draws the frame took");
}

/// A framebuffer object of `n` 64x64 colour targets and a depth/stencil
/// buffer; bound.
unsafe fn target(n: usize) {
    let (mut fbo, mut rb) = (0, [0; 5]);
    glGenFramebuffers(1, &mut fbo);
    glBindFramebuffer(GL_FRAMEBUFFER, fbo);
    glGenRenderbuffers(5, rb.as_mut_ptr());
    let at = [0, 1, 2, 3].map(|i| GL_COLOR_ATTACHMENT0 + i);
    for (&r, &a) in rb[..n].iter().zip(&at) {
        glBindRenderbuffer(GL_RENDERBUFFER, r);
        glRenderbufferStorage(GL_RENDERBUFFER, GL_RGBA8, 64, 64);
        glFramebufferRenderbuffer(GL_FRAMEBUFFER, a, GL_RENDERBUFFER, r);
    }
    glBindRenderbuffer(GL_RENDERBUFFER, rb[4]);
    glRenderbufferStorage(GL_RENDERBUFFER, GL_DEPTH24_STENCIL8_OES, 64, 64);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_ATTACHMENT, GL_RENDERBUFFER, rb[4]);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_STENCIL_ATTACHMENT, GL_RENDERBUFFER, rb[4]);
    if n > 1 {
        glDrawBuffers(n as i32, at.as_ptr());
    }
    assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
    glEnable(GL_DEPTH_TEST);
    glEnable(GL_STENCIL_TEST);
}

/// A program that draws points at `at` into `n` targets, in the colour the
/// text `colour` makes of the uniform `u` and the varying `v`; in use.
unsafe fn program(n: usize, colour: &str) -> u32 {
    let p = glCreateProgram();
    let vs =
        "in vec4 a;\nuniform vec4 at;\nout vec4 v;\nvoid main() { gl_Position = at; gl_PointSize = 1.0; v = a; }\n";
    let fs = "precision highp float;\nuniform vec4 u;\nin vec4 v;\n";
    let (vs, fs) = if n == 1 {
        let old = |s: &str, inout| s.replace("in vec4", inout).replace("out vec4", "varying vec4");
        (old(vs, "attribute vec4"), format!("{}void main() {{ gl_FragColor = {colour}; }}\n", old(fs, "varying vec4")))
    } else {
        let outs: String = (0..n).map(|i| format!("layout(location = {i}) out vec4 o{i};\n")).collect();
        let sets: String = (0..n).map(|i| format!("o{i} = c;\n")).collect();
        (
            format!("#version 300 es\n{vs}"),
            format!("#version 300 es\n{fs}{outs}void main() {{\nvec4 c = {colour};\n{sets}}}\n"),
        )
    };
    for (kind, text) in [(GL_VERTEX_SHADER, &vs), (GL_FRAGMENT_SHADER, &fs)] {
        let s = glCreateShader(kind);
        let text = CString::new(text.as_str()).unwrap();
        glShaderSource(s, 1, &text.as_ptr(), null());
        glCompileShader(s);
        glAttachShader(p, s);
        glDeleteShader(s);
    }
    glLinkProgram(p);
    let mut ok = 0;
    glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
    assert_eq!(ok, 1, "{colour}");
    glUseProgram(p);
    p
}

fn kicks() -> usize {
    mock_g31::with(|m| m.kicks.len())
}

fn nothing_lost(what: &str) {
    // SAFETY: a plain GL call.
    let error = unsafe { glGetError() };
    let lost = yakogl::backend::yakogl_gpu_work_lost();
    assert_eq!((error, lost, yakogl::backend::yakogl_draws_refused()), (0, 0, 0), "{what}: GL error, lost, refused");
}

/// The programs that fill the code arena: small ones, together longer than a
/// large one, and large ones, drawn in turn. The large ones are more than
/// the frame remembers (PROGRAM_CACHE_ENTRIES, 16), so each draw takes room.
const SMALL: usize = 24;
const LARGE: usize = 20;

#[test]
fn a_full_frame_can_be_ended() {
    mock_g31::install();
    // SAFETY: EGL 1.5's and GL ES 2.0's calls on this thread, with live
    // pointers; the attribute lists end with EGL_NONE.
    unsafe {
        let dpy = eglGetDisplay(null_mut());
        assert_eq!(eglInitialize(dpy, null_mut(), null_mut()), 1);
        let attribs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES2_BIT, EGL_NONE];
        let (mut cfg, mut n) = (null_mut(), 0);
        assert!(eglChooseConfig(dpy, attribs.as_ptr(), &mut cfg, 1, &mut n) == 1 && n == 1);
        let surf = eglCreatePbufferSurface(dpy, cfg, [EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE].as_ptr());
        let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, 2, EGL_NONE].as_ptr());
        assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1);
        target(1);
        frames(1, "one target");

        /* the most a frame has: four targets, each with a Blend descriptor
         * in every draw and a preload at the end */
        #[cfg(not(feature = "report-es2"))]
        {
            let ctx = eglCreateContext(dpy, cfg, null_mut(), [EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE].as_ptr());
            assert_eq!(eglMakeCurrent(dpy, surf, surf, ctx), 1);
            target(4);
            frames(4, "four targets");
        }
    }
}

/// Frames into the bound framebuffer object of `n` colour targets that their
/// draws fill.
unsafe fn frames(n: usize, target: &str) {
    /* two programs whose draws take different room */
    let programs = [program(n, "u"), program(n, "u + v")];

    /* a cleared frame, then two that start from the one before: their
     * ends load the colour, the depth and the stencil */
    for shift in 0..16 {
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        let start = kicks();
        /* the draws of the open frame */
        let (mut seen, mut draws) = (start, 0);
        for k in 0.. {
            glUseProgram(programs[usize::from(k % 200 >= shift)]);
            glDrawArrays(GL_POINTS, 0, 1);
            if kicks() != seen {
                /* this draw did not fit and opened the next frame */
                seen = kicks();
                walk_chain(draws, &format!("{target}: {shift} small draws first, frame {}", seen - start));
                draws = 0;
            }
            draws += 1;
            if seen == start + 3 {
                break;
            }
            assert!(k < 20000, "{target}: no frame was split");
        }
        nothing_lost(&format!("{target}: {shift} small draws first"));
        glFlush();
        nothing_lost(&format!("{target}: {shift} small draws first, the last frame"));
        walk_chain(draws, &format!("{target}: {shift} small draws first, the last frame"));
    }

    /* the code: a frame that starts from the one before, whose end
     * uploads the shaders that load it, filled with programs of
     * different code. The small ones first move the place the large
     * ones start at, so that what is left of the arena when a program
     * does not fit is small once, whatever the programs' lengths */
    let term = |k: usize| format!("sin(u * {k}.5) + cos(u.yzwx * {k}.25) * exp2(u.zwxy + {k}.0)");
    let small: Vec<u32> = (1..=SMALL).map(|k| program(n, &format!("u * {k}.5"))).collect();
    let large: Vec<u32> =
        (0..LARGE).map(|k| program(n, &(0..3).map(|t| term(3 * k + t)).collect::<Vec<_>>().join(" + "))).collect();
    for shift in 0..=SMALL {
        let what = format!("{target}: {shift} small programs first");
        glUseProgram(small[0]);
        glClear(GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glDrawArrays(GL_POINTS, 0, 1);
        glFlush();
        let start = kicks();
        let mut draws = 0;
        for &p in small[..shift].iter().chain(large.iter().cycle().take(2000)) {
            glUseProgram(p);
            glDrawArrays(GL_POINTS, 0, 1);
            if kicks() != start {
                break;
            }
            draws += 1;
        }
        assert_eq!(kicks(), start + 1, "{what}: the programs fill the arena");
        walk_chain(draws, &what);
        nothing_lost(&what);
        glFlush();
        nothing_lost(&format!("{what}, the last frame"));
        walk_chain(1, &format!("{what}, the last frame"));
    }

    /* the compiler's store holds one target count's programs, not two */
    glUseProgram(0);
    for p in programs.into_iter().chain(small).chain(large) {
        glDeleteProgram(p);
    }
}
