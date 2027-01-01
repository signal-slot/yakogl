// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR back end across the wrap of its 32-bit kick ids (issue
//! #29208; the rule is src/core/kick_order.rs): a finished job reads
//! finished, a running or a parked one pending, and a wait takes the job it
//! is for.
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and PowerVR
//! back end over a host OSAL whose kicks complete when something waits for
//! them or the test says so. The ids are set a few kicks before `u32::MAX`
//! (`set_last_kick`). Fences are 64 bits wide and do not wrap, so they say
//! which job an id meant. Nothing is rasterised.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_kick_wrap
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::backend::{kick_id, kick_pending, wait_kick};
use yakogl::gl::consts::*;
use yakogl::gl::egl::*;
use yakogl::gl::egl_consts::*;
use yakogl::gl::es3::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::hooks::next_kick;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::pvr::backend::{pvr_kick_parked, pvr_last_kick, set_last_kick};

/// The last kick submitted when a scene starts, and the kicks it takes at
/// least to be well past the wrap.
const START: u32 = u32::MAX - 4;
const STEPS: usize = 10;

/// The id after `id`: 0 is no kick's, 1 only the first one's.
fn after(id: u32) -> u32 {
    if id == u32::MAX {
        2
    } else {
        id + 1
    }
}

/// The fences waited for inside `f`, and its answer.
fn waits<R>(f: impl FnOnce() -> R) -> (Vec<i64>, R) {
    let n = events().len();
    let r = f();
    let waited = events()[n..].iter().filter_map(|e| if let Ev::Wait(f) = e { Some(*f) } else { None }).collect();
    (waited, r)
}

/// A page in A, its vertices bound in B too, B current; every job is done
/// and `last` is the id of the last one.
fn scene(setup: Setup, last: u32) -> (Rig, Page) {
    let r = rig(setup);
    let pg = page();
    clear();
    draw(3, PAGE);
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    r.to_b();
    use_vertices(pg.vbo);
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(pg.flat);
        glFinish();
    }
    complete_all();
    set_last_kick(last);
    forget();
    assert_eq!((pvr_last_kick(), next_kick(), kick_id()), (Some(last), after(last), after(last)));
    (r, pg)
}

/// A frame of B's window, left open: its id.
fn window_frame() -> u32 {
    clear();
    draw(15, WINDOW);
    let id = kick_id();
    assert!(id != 0 && kick_pending(id), "kick {id} is being recorded");
    id
}

/// A GL and an EGL fence sync behind what was recorded so far.
fn syncs(r: &Rig) -> (GLsync, EGLSync) {
    // SAFETY: a current context; no attributes.
    let s = unsafe {
        (
            glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0),
            eglCreateSync(r.dpy, EGL_SYNC_FENCE as EGLenum, core::ptr::null()),
        )
    };
    assert!(!s.0.is_null() && !s.1.is_null());
    s
}

/// Whether the two syncs are signaled: both or neither.
fn signaled(r: &Rig, s: (GLsync, EGLSync)) -> bool {
    let (mut gl, mut egl): (GLint, EGLAttrib) = (0, 0);
    // SAFETY: live syncs and out pointers.
    unsafe {
        glGetSynciv(s.0, GL_SYNC_STATUS, 1, core::ptr::null_mut(), &mut gl);
        assert_eq!(eglGetSyncAttrib(r.dpy, s.1, EGL_SYNC_STATUS, &mut egl), 1);
    }
    let (gl, egl) = (gl as GLenum == GL_SIGNALED, egl == EGL_SIGNALED as EGLAttrib);
    assert_eq!(gl, egl, "the GL and the EGL sync agree");
    gl
}

fn delete(r: &Rig, s: (GLsync, EGLSync)) {
    // SAFETY: live syncs.
    unsafe {
        glDeleteSync(s.0);
        eglDestroySync(r.dpy, s.1);
    }
}

/// A window's swap leaves its own frame running and waits for the frame
/// before, that one alone, at every frame across the wrap.
#[test]
fn a_swap_waits_for_the_frame_before_and_no_other() {
    let (r, _pg) = scene(Setup::TODAY, START);
    let mut frames: Vec<(u32, i64)> = Vec::new();
    let mut expected = START;
    for i in 0..STEPS {
        let (waited, id) = waits(|| {
            let id = window_frame();
            r.swap_b();
            id
        });
        expected = after(expected);
        assert_eq!(id, expected, "frame {i}");
        assert!(kick_pending(id), "frame {i}: kick {id} runs");
        for f in &frames {
            assert!(!kick_pending(f.0), "frame {i}: kick {} has finished", f.0);
        }
        /* the first swap has no frame before it */
        if let Some(f) = frames.last() {
            assert_eq!(waited, [f.1], "frame {i}, kick {id}");
        }
        frames.push((id, fences().0));
    }
    assert!(frames[0].0 > frames[STEPS - 1].0, "the ids wrapped: {frames:?}");
}

/// A sync is unsignaled while its job runs and signaled once it finished; a
/// client wait takes the sync's own job. So is one made with nothing
/// recorded since the submit, the id of which is `kick_id() - 1`.
#[test]
fn a_sync_follows_its_own_job() {
    let (r, _pg) = scene(Setup::TODAY, START);
    for i in 0..STEPS {
        let id = window_frame();
        let first = syncs(&r);
        let (fence, submits) = (fences().0, kicks().len());
        let second = syncs(&r);
        assert!(!signaled(&r, first) && !signaled(&r, second), "step {i}: kick {id} runs");
        assert!(kick_pending(id) && kick_pending(kick_id().wrapping_sub(1)), "step {i}: kick {id} runs");
        if i % 2 == 0 {
            complete_all();
        } else {
            // SAFETY: live syncs.
            let (waited, ok) = waits(|| unsafe {
                if i % 4 == 1 {
                    eglClientWaitSync(r.dpy, second.1, 0, EGL_FOREVER) == EGL_CONDITION_SATISFIED
                } else {
                    glClientWaitSync(second.0, 0, u64::MAX) == GL_CONDITION_SATISFIED
                }
            });
            assert_eq!((waited, ok), (vec![fence], true), "step {i}: the wait for kick {id}");
        }
        let (waited, both) = waits(|| signaled(&r, first) && signaled(&r, second));
        assert!(both && waited.is_empty(), "step {i}: kick {id} finished");
        assert!(!kick_pending(id) && !kick_pending(kick_id().wrapping_sub(1)), "step {i}: kick {id} finished");
        assert_eq!(kicks().len(), submits, "step {i}: nothing submitted");
        delete(&r, first);
        delete(&r, second);
    }
}

/// Three jobs run: a wait for each, the oldest first, takes that one and
/// leaves the newer ones and the open frame.
#[test]
fn a_wait_takes_its_own_job_of_several() {
    for last in (u32::MAX - 5..=u32::MAX).chain([7]) {
        let (_r, _pg) = scene(Setup::TODAY, last);
        let jobs = [(); 3].map(|()| {
            let id = window_frame();
            // SAFETY: a plain GL call.
            unsafe { glFlush() };
            (id, fences().0)
        });
        let open = window_frame();
        for (i, &(id, fence)) in jobs.iter().enumerate() {
            assert!(kick_pending(id), "after {last}: kick {id} runs");
            assert_eq!(waits(|| wait_kick(id)), (vec![fence], Some(0)), "after {last}: the wait for kick {id}");
            for (k, j) in jobs.iter().enumerate() {
                assert_eq!(kick_pending(j.0), k > i, "after {last}: kick {} once {id} finished", j.0);
            }
        }
        assert!(kick_pending(open) && kicks().len() == 3, "after {last}: kick {open} is open");
    }
}

/// A frame parked on either side of the wrap, with window frames submitted
/// past it: its id stays pending until its own kick has completed, and the
/// ids of the window's kicks follow their kicks.
#[test]
fn a_parked_frame_is_pending_until_its_kick_completes() {
    for last in (u32::MAX - 5..=u32::MAX).chain([7]) {
        for submit_by_wait in [true, false] {
            let (r, pg) = scene(Setup::PARKS, last);
            r.to_a();
            // SAFETY: plain GL calls.
            unsafe {
                glUseProgram(pg.flat);
                glBindFramebuffer(GL_FRAMEBUFFER, pg.fbo);
            }
            clear();
            draw(3, PAGE);
            let page = kick_id();
            assert_eq!(page, after(last));
            r.to_b();
            assert!(pvr_kick_parked(page), "after {last}: kick {page} is parked");
            assert_eq!((pvr_last_kick(), kick_id()), (Some(last), after(page)), "nothing was submitted");
            /* the GL core's id of the last number before the open one */
            assert!(pvr_kick_parked(kick_id().wrapping_sub(1)) && kick_pending(kick_id().wrapping_sub(1)));

            let mut frames: Vec<(u32, i64)> = Vec::new();
            for _ in 0..4 {
                let id = window_frame();
                assert_eq!(id, after(frames.last().map_or(page, |f| f.0)), "after {last}");
                r.swap_b();
                assert_eq!(pvr_last_kick(), Some(id), "after {last}");
                assert!(kick_pending(page) && pvr_kick_parked(page), "after {last}: {page} is parked still");
                assert!(kick_pending(id) && !pvr_kick_parked(id), "after {last}: kick {id} runs");
                for f in &frames {
                    assert!(!kick_pending(f.0), "after {last}: kick {} has finished", f.0);
                }
                frames.push((id, fences().0));
            }
            assert!(kicks_of(PAGE).is_empty(), "after {last}: no swap submitted the page");

            complete_all();
            assert!(kick_pending(page), "after {last}: {page} has not been submitted");
            assert!(frames.iter().all(|f| !kick_pending(f.0)), "after {last}: {frames:?} have finished");
            if submit_by_wait {
                let (waited, rc) = waits(|| wait_kick(page));
                let fence = kicks_of(PAGE)[0].fence;
                assert_eq!((waited, rc), (vec![fence], Some(0)), "after {last}: the wait for kick {page}");
            } else {
                /* submitted around an open frame, which takes its number over */
                let open = window_frame();
                yakogl::pvr::backend::pvr_submit_parked();
                assert_eq!(kicks_of(PAGE).len(), 1, "after {last}");
                complete_all();
                assert!(kick_pending(open) && kick_pending(page), "after {last}: both name the open frame");
                // SAFETY: a plain GL call.
                unsafe { glFlush() };
                let fence = fences().0;
                assert!(kick_pending(open) && kick_pending(page), "after {last}: its kick runs");
                assert_eq!(waits(|| wait_kick(page)), (vec![fence], Some(0)), "after {last}");
                assert!(!kick_pending(open));
            }
            assert!(!kick_pending(page) && !pvr_kick_parked(page), "after {last}: kick {page} finished");
        }
    }
}

/// An id any number of kicks old is a finished one: nothing to wait for and
/// nothing submitted.
#[test]
fn an_old_id_is_not_pending() {
    let (_r, _pg) = scene(Setup::TODAY, 7);
    let open = window_frame();
    for old in [7, 1, u32::MAX, u32::MAX - 1, 0x8000_0008, 0x8000_0007, 0x7fff_ffff, 100] {
        assert!(!kick_pending(old), "{old}, the last kick submitted being 7");
        assert_eq!(waits(|| wait_kick(old)), (vec![], Some(0)), "{old}");
    }
    assert!(kick_pending(open) && kicks().is_empty(), "the open frame is still open");
}

const VS_SAMPLES: &str = "attribute vec4 p;\nuniform sampler2D t;\n\
    void main() { gl_Position = p + texture2DLod(t, p.xy, 0.0); }\n";
const FS_PLAIN: &str = "precision mediump float;\nvoid main() { gl_FragColor = vec4(0.5); }\n";

/// A program whose vertex shader samples unit 0, in use.
fn vertex_sampler() {
    // SAFETY: plain GL calls; the sources live for the calls.
    unsafe {
        let p = glCreateProgram();
        for (ty, text) in [(GL_VERTEX_SHADER, VS_SAMPLES), (GL_FRAGMENT_SHADER, FS_PLAIN)] {
            let c = std::ffi::CString::new(text).unwrap();
            let s = glCreateShader(ty);
            glShaderSource(s, 1, [c.as_ptr()].as_ptr(), core::ptr::null());
            glCompileShader(s);
            glAttachShader(p, s);
        }
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links: {:?}", logs());
        glUseProgram(p);
        glUniform1i(glGetUniformLocation(p, c"t".as_ptr()), 0);
    }
}

/// A vertex shader samples what a running kick renders: the reader's kick
/// names the writer's fence, whichever side of the wrap the two ids are.
#[test]
fn a_vertex_shader_waits_for_the_kick_that_writes_its_texture() {
    for last in (u32::MAX - 3..=u32::MAX).chain([7]) {
        let (r, pg) = scene(Setup::TODAY, last);
        r.to_a();
        let (out, flat) = (fbo(texture(WINDOW)), pg.flat);
        // SAFETY: plain GL calls.
        unsafe {
            glUseProgram(flat);
            glBindFramebuffer(GL_FRAMEBUFFER, pg.fbo);
        }
        clear();
        draw(3, PAGE);
        let writer = kick_id();
        // SAFETY: plain GL calls.
        unsafe {
            glFlush();
            glBindFramebuffer(GL_FRAMEBUFFER, out);
            glBindTexture(GL_TEXTURE_2D, pg.tex);
        }
        let fence = fences().0;
        vertex_sampler();
        clear();
        draw(9, WINDOW);
        // SAFETY: a plain GL call.
        unsafe { glFlush() };
        let reader = kicks_of(WINDOW);
        assert_eq!(reader.len(), 1);
        assert_eq!(i64::from(reader[0].k.frag.geom_after), fence, "after {last}: the kick that samples {writer}'s");
    }
}
