// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A draw whose VERTEX shader samples a texture that a kick still in flight
//! writes: its kick names that kick (`PvrRenderKick::frag.geom_after`), and
//! the driver then queues the kick's geometry command behind a fence on the
//! GPU (driver/rust/src/gpu/pvr/render.rs, `submit`, "the geometry's
//! fence"; its tests there read the queued commands). The CPU waits for
//! nothing.
//!
//! Why: the fragment commands of all kicks run in submit order, so a
//! fragment shader that samples an earlier kick's target needs nothing. The
//! geometry commands run in order among themselves only: a kick's geometry
//! phase starts while earlier kicks' fragment phases still render, and a
//! vertex shader that samples one of their targets reads it half written
//! (glmark2 terrain's height and normal maps, every frame:
//! tools/cts/log/2026-12-23-am62p-glmark2-b593a1dd-hwperf/hwperf-decode.txt,
//! drain 3, seq 135 to 137).
//!
//! The cases, on the real EGL, GL core and PowerVR back end over the
//! recording platform of tests/common/pvr_egl_rig.rs (a kick completes when
//! something waits for it, or when the test says so):
//!
//! - the writer is in flight: the reader's kick names it, nothing waits;
//! - the writer has completed: the kick names nothing, and is byte for byte
//!   the kick of the same calls with the writer in flight less that word;
//! - a kick whose vertex stage samples no such texture (a fragment shader
//!   sampling the same in-flight target, a vertex shader sampling a texture
//!   no kick wrote) names nothing;
//! - the writer is the kick still open (the texture is an attachment of the
//!   framebuffer the draw renders into, a feedback loop): nothing, a kick
//!   cannot wait for itself, whether the frame is the one that began the
//!   target or a later frame of the same framebuffer;
//! - the reader joins a frame that already has draws, and a frame samples
//!   two writers: the kick names the newest;
//! - the writer is another context's frame, parked at eglMakeCurrent: the
//!   GL core submits it before the reader's draw, and the reader's kick
//!   names it, whether the reader's frame begins with that draw or is open
//!   already (the parked frame's numbers are then the open frame's own, and
//!   still stand for the kick in flight);
//! - the texture's mipmap chain is made by later kicks: the last of them is
//!   named, also for a texture no kick rendered level 0 of;
//! - the chain is made by the transfer queue (the second feature row): no
//!   kick goes out before the chain has completed, so nothing is named.
//!
//! HOST-ONLY: what the GPU reads is not seen here.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_vertex_tex_order
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap --test pvr_vertex_tex_order
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! gate: test host-test,gpu-powervr,shaderc-online,pvr-tq-mipmap
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use core::ffi::c_char;

use yakogl::gl::consts::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::osal::render::PvrRenderKick;

/* ---- programs and targets ------------------------------------------------------ */

/// The sizes of the test's targets: a kick's size says which it renders.
/// `MAP` and `MAP2` are sampled, `OUT` is where the readers draw.
const MAP: u32 = PAGE;
const MAP2: u32 = 48;
const OUT: u32 = 80;
/// A target whose chain is two levels: with the level 0 kick and the
/// reader's, as many kicks as the back end has frame sets, so that no frame
/// waits for a set (a wait this test would otherwise have to tell apart).
const SMALL: u32 = 4;
/// A second such target, whose chain is in flight while the first is read.
#[cfg(not(feature = "pvr-tq-mipmap"))]
const SMALL2: u32 = 8;

/// A vertex shader that samples unit 0, as terrain's reads its height map.
const VS_SAMPLES: &str = "attribute vec4 p;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { uv = p.xy; gl_Position = p + texture2DLod(t, p.xy, 0.0); }\n";
const VS_PLAIN: &str = "attribute vec4 p;\nvarying vec2 uv;\nvoid main() { uv = p.xy; gl_Position = p; }\n";
const FS_FLAT: &str = "precision mediump float;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = vec4(uv, 0.5, 1.0); }\n";
const FS_SAMPLES: &str = "precision mediump float;\nuniform sampler2D t;\nvarying vec2 uv;\n\
    void main() { gl_FragColor = texture2D(t, uv); }\n";

fn shader(ty: GLenum, text: &str) -> GLuint {
    let c = std::ffi::CString::new(text).unwrap();
    // SAFETY: plain GL calls; one NUL-terminated source.
    unsafe {
        let s = glCreateShader(ty);
        let p: [*const c_char; 1] = [c.as_ptr()];
        glShaderSource(s, 1, p.as_ptr(), core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_eq!(ok, 1, "{text:?} did not compile: {:?}", logs());
        s
    }
}

/// A program of the two sources whose sampler, if it has one, reads unit 0.
fn program(vs: &str, fs: &str) -> GLuint {
    let (v, f) = (shader(GL_VERTEX_SHADER, vs), shader(GL_FRAGMENT_SHADER, fs));
    // SAFETY: plain GL calls.
    unsafe {
        let p = glCreateProgram();
        glAttachShader(p, v);
        glAttachShader(p, f);
        glBindAttribLocation(p, 0, c"p".as_ptr());
        glLinkProgram(p);
        let mut ok: GLint = 0;
        glGetProgramiv(p, GL_LINK_STATUS, &mut ok);
        assert_eq!(ok, 1, "the program links: {:?}", logs());
        glUseProgram(p);
        let t = glGetUniformLocation(p, c"t".as_ptr());
        if t >= 0 {
            glUniform1i(t, 0);
        }
        p
    }
}

/// What every case starts from: the rig (context A current), three targets
/// and three programs, everything submitted so far complete and forgotten.
struct Scene {
    _r: Rig,
    map: (GLuint, GLuint),
    map2: (GLuint, GLuint),
    out: (GLuint, GLuint),
    flat: GLuint,
    vs_samples: GLuint,
    fs_samples: GLuint,
}

fn scene() -> Scene {
    let r = rig(Setup::TODAY);
    vertices();
    let target = |size| {
        let t = texture(size);
        (t, fbo(t))
    };
    let s = Scene {
        map: target(MAP),
        map2: target(MAP2),
        out: target(OUT),
        flat: program(VS_PLAIN, FS_FLAT),
        vs_samples: program(VS_SAMPLES, FS_FLAT),
        fs_samples: program(VS_PLAIN, FS_SAMPLES),
        _r: r,
    };
    settle();
    s
}

/// Everything recorded is submitted, completes, and is forgotten.
fn settle() {
    // SAFETY: a plain GL call.
    unsafe { glFinish() };
    complete_all();
    forget();
}

/// Submit what is recorded; nothing completes.
fn flush() {
    // SAFETY: a plain GL call.
    unsafe { glFlush() };
}

/// Render `n` vertices with the flat program into target `t` of `size`,
/// after a clear: one frame, left open.
fn render(s: &Scene, t: (GLuint, GLuint), size: u32, n: u32) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindFramebuffer(GL_FRAMEBUFFER, t.1);
        glUseProgram(s.flat);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
    clear();
    draw(n, size);
}

/// Draw `n` vertices with `prog` sampling `tex` into the bound framebuffer.
fn sample(prog: GLuint, tex: GLuint, size: u32, n: u32) {
    // SAFETY: plain GL calls.
    unsafe {
        glUseProgram(prog);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex);
    }
    draw(n, size);
}

fn bind(t: (GLuint, GLuint)) {
    // SAFETY: a plain GL call.
    unsafe { glBindFramebuffer(GL_FRAMEBUFFER, t.1) };
}

/* ---- what the tests read -------------------------------------------------------- */

/// The kick each submitted kick's geometry waits for, by fence (0: none).
fn named() -> Vec<(i64, u32)> {
    kicks().iter().map(|k| (k.fence, k.k.frag.geom_after)).collect()
}

/// The one kick that renders a target of `size`.
fn kick_of(size: u32) -> Kick {
    let k = kicks_of(size);
    assert_eq!(k.len(), 1, "one kick of {size}: {:?}", kicks());
    k[0].clone()
}

fn waits() -> Vec<Ev> {
    events().into_iter().filter(|e| matches!(e, Ev::Wait(_))).collect()
}

/// No kick names itself, a later kick or a kick that was never submitted.
fn names_are_earlier_kicks() {
    for k in kicks() {
        assert!(i64::from(k.k.frag.geom_after) < k.fence, "kick {} names {}", k.fence, k.k.frag.geom_after);
    }
}

/// The kick's bytes with the word under test zeroed.
fn bytes_less_the_name(k: &Kick) -> Vec<u8> {
    let mut c = k.k;
    c.frag.geom_after = 0;
    // SAFETY: PvrRenderKick is plain data; the backend zeroes its padding.
    unsafe { core::slice::from_raw_parts(&c as *const PvrRenderKick as *const u8, size_of::<PvrRenderKick>()) }.to_vec()
}

/* ---- the writer in flight, and completed ----------------------------------------- */

/// Terrain's shape: a map is rendered, and the next pass's vertex shader
/// samples it. `completed`: the map's kick has completed before the
/// reader's kick is built.
fn map_then_reader(completed: bool) -> (Kick, Kick, Vec<Ev>) {
    let s = scene();
    render(&s, s.map, MAP, 3);
    bind(s.out);
    clear();
    sample(s.vs_samples, s.map.0, OUT, 9);
    if completed {
        complete_all();
    }
    flush();
    names_are_earlier_kicks();
    (kick_of(MAP), kick_of(OUT), waits())
}

#[test]
fn a_vertex_shader_that_samples_a_target_in_flight_names_its_kick_and_nothing_waits() {
    let (map, out, waits) = map_then_reader(false);
    assert!(map.fence < out.fence, "the map is submitted first");
    assert_eq!(map.k.frag.geom_after, 0, "the map's kick samples nothing");
    assert_eq!(i64::from(out.k.frag.geom_after), map.fence, "the reader's geometry waits for the map's kick");
    assert!(out.draws.ends_with(&[9]));
    assert_eq!(waits, [], "the CPU waits for nothing");
}

#[test]
fn a_writer_that_has_completed_is_not_named_and_the_kick_is_otherwise_the_same() {
    let (_, fenced, _) = map_then_reader(false);
    let (map, plain, waits) = map_then_reader(true);
    assert_eq!((map.k.frag.geom_after, plain.k.frag.geom_after), (0, 0));
    assert_eq!(waits, []);
    assert_eq!(plain.draws, fenced.draws);
    assert_eq!(bytes_less_the_name(&plain), bytes_less_the_name(&fenced), "the name is the only difference");
}

/* ---- kicks whose vertex stage samples no such texture ------------------------------ */

#[test]
fn a_fragment_shader_that_samples_a_target_in_flight_names_nothing() {
    let s = scene();
    render(&s, s.map, MAP, 3);
    bind(s.out);
    clear();
    sample(s.fs_samples, s.map.0, OUT, 9);
    flush();
    assert_eq!(named().iter().map(|n| n.1).collect::<Vec<_>>(), [0, 0], "{:?}", kicks());
    assert_eq!(waits(), []);
}

#[test]
fn a_vertex_shader_that_samples_a_texture_no_kick_wrote_names_nothing() {
    let s = scene();
    // an uploaded texture, while another target's kick is in flight
    let up = texture(MAP2);
    let texels = vec![0x40u8; (MAP2 * MAP2 * 4) as usize];
    // SAFETY: plain GL calls; `texels` holds the image.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, up);
        let (w, p) = (MAP2 as GLsizei, texels.as_ptr() as *const core::ffi::c_void);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, w, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
    }
    render(&s, s.map, MAP, 3);
    bind(s.out);
    clear();
    sample(s.vs_samples, up, OUT, 9);
    flush();
    assert_eq!(kicks().len(), 2, "{:?}", kicks());
    assert_eq!(named().iter().map(|n| n.1).collect::<Vec<_>>(), [0, 0], "{:?}", kicks());
    assert_eq!(waits(), []);
}

/* ---- writer and reader are the same framebuffer ------------------------------------ */

#[test]
fn a_texture_the_open_frame_renders_into_is_not_named() {
    let s = scene();
    // the frame that writes the map is the frame that samples it (a
    // feedback loop, undefined in GL): no kick can wait for itself
    render(&s, s.map, MAP, 3);
    sample(s.vs_samples, s.map.0, MAP, 9);
    flush();
    names_are_earlier_kicks();
    let own: Vec<u32> = kicks_of(MAP).iter().map(|k| k.k.frag.geom_after).collect();
    assert!(!own.is_empty() && own.iter().all(|&a| a == 0), "{:?}", kicks());
    assert_eq!(waits(), []);
}

#[test]
fn a_later_frame_of_the_same_framebuffer_names_nothing_either() {
    let s = scene();
    render(&s, s.map, MAP, 3);
    flush();
    // The same framebuffer again, its vertex shader sampling its own
    // attachment: the newest writer of the texture is this frame (the GL
    // core's render-into stamp is the draw's own kick), still a feedback
    // loop.
    sample(s.vs_samples, s.map.0, MAP, 9);
    flush();
    names_are_earlier_kicks();
    let k = kicks_of(MAP);
    assert_eq!(k.len(), 2, "{:?}", kicks());
    assert!(k[1].draws.ends_with(&[9]));
    assert_eq!((k[0].k.frag.geom_after, k[1].k.frag.geom_after), (0, 0));
    assert_eq!(waits(), []);
}

/* ---- the reader joins a frame that already has draws; two writers -------------------- */

#[test]
fn a_reader_that_joins_a_frame_with_draws_makes_that_frames_kick_name_the_writer() {
    let s = scene();
    render(&s, s.map, MAP, 3);
    // the frame is open with a draw that samples nothing ...
    render(&s, s.out, OUT, 6 + 3);
    assert_eq!(kicks().len(), 1, "the map's kick went out at the target change: {:?}", kicks());
    // ... and a draw whose vertex shader samples the map joins it
    sample(s.vs_samples, s.map.0, OUT, 12);
    flush();
    names_are_earlier_kicks();
    let (map, out) = (kick_of(MAP), kick_of(OUT));
    assert!(out.draws.ends_with(&[9, 12]), "one frame holds both draws: {:?}", out.draws);
    assert_eq!(i64::from(out.k.frag.geom_after), map.fence);
    assert_eq!(waits(), []);
}

#[test]
fn a_frame_that_samples_two_targets_in_flight_names_the_newer_whatever_the_order() {
    for newer_first in [false, true] {
        let s = scene();
        render(&s, s.map, MAP, 3);
        render(&s, s.map2, MAP2, 3);
        bind(s.out);
        clear();
        let order = if newer_first { [s.map2.0, s.map.0] } else { [s.map.0, s.map2.0] };
        sample(s.vs_samples, order[0], OUT, 9);
        sample(s.vs_samples, order[1], OUT, 12);
        flush();
        names_are_earlier_kicks();
        let (map, map2, out) = (kick_of(MAP), kick_of(MAP2), kick_of(OUT));
        assert!(map.fence < map2.fence && map2.fence < out.fence);
        assert_eq!(i64::from(out.k.frag.geom_after), map2.fence, "newer first: {newer_first}");
        assert_eq!((map.k.frag.geom_after, map2.k.frag.geom_after), (0, 0));
        assert_eq!(waits(), []);
    }
}

#[test]
fn the_frame_after_a_fenced_one_names_nothing_of_its_own_accord() {
    let s = scene();
    render(&s, s.map, MAP, 3);
    bind(s.out);
    clear();
    sample(s.vs_samples, s.map.0, OUT, 9);
    // a second target's frame, which samples nothing, follows
    render(&s, s.map2, MAP2, 3);
    flush();
    names_are_earlier_kicks();
    assert_eq!(i64::from(kick_of(OUT).k.frag.geom_after), kick_of(MAP).fence);
    assert_eq!(kick_of(MAP2).k.frag.geom_after, 0, "the word is the frame's, not the back end's");
}

/* ---- the writer is a parked frame ------------------------------------------------------ */

/// Context A rendered the page and its frame is parked; B, current, draws
/// into its window with a vertex shader that samples the page. `joins`: B's
/// frame is open with a draw of its own when the sampling draw comes, so
/// the parked frame is submitted around an open frame.
fn parked_writer_then_reader(joins: bool) {
    let p = parked_page(Setup::PARKS);
    let vs_samples = program(VS_SAMPLES, FS_FLAT);
    // SAFETY: a plain GL call.
    unsafe { glUseProgram(p.pg.flat) };
    assert!(kicks().is_empty(), "the page is still parked: {:?}", kicks());
    clear();
    if joins {
        draw(9, WINDOW);
        assert!(kicks().is_empty(), "B's frame is open beside the parked one: {:?}", kicks());
    }
    sample(vs_samples, p.pg.tex, WINDOW, 15);
    let page = p.page_kick();
    assert_eq!(parked_counters().2, 1, "the sampled page was submitted before the draw: {:?}", logs());
    p.r.swap_b();
    names_are_earlier_kicks();
    let win = kick_of(WINDOW);
    assert!(page.fence < win.fence, "the page is submitted first");
    assert!(win.draws.ends_with(if joins { &[9, 15] } else { &[15] }), "joins {joins}: {:?}", win.draws);
    let ev = events();
    let (page_at, win_at) = (submit_at(&ev, page.fence).unwrap(), submit_at(&ev, win.fence).unwrap());
    assert!(!ev[..win_at].contains(&Ev::Wait(page.fence)), "the page is in flight at the reader's kick: {ev:?}");
    assert!(page_at < win_at);
    assert_eq!(page.k.frag.geom_after, 0, "the page's kick samples nothing");
    assert_eq!(i64::from(win.k.frag.geom_after), page.fence, "joins {joins}: the reader waits for the page");
}

#[test]
fn a_parked_writer_is_submitted_and_named_by_the_reader_that_begins_a_frame() {
    parked_writer_then_reader(false);
}

#[test]
fn a_parked_writer_is_named_by_a_reader_whose_frame_was_open_when_it_was_submitted() {
    parked_writer_then_reader(true);
}

/// The other side of the same numbers: the open frame's own number, which
/// the parked frame's kick took, is not a render of the open frame's
/// attachment. A texture the open frame renders into names nothing after a
/// parked frame was submitted around it.
#[test]
fn the_open_frames_own_attachment_names_nothing_after_a_parked_frame_went_out_around_it() {
    let p = parked_page(Setup::PARKS);
    let vs_samples = program(VS_SAMPLES, FS_FLAT);
    let own = texture(OUT);
    let own = (own, fbo(own));
    // SAFETY: a plain GL call.
    unsafe { glUseProgram(p.pg.flat) };
    bind(own);
    clear();
    draw(9, OUT);
    // the page goes out around the open frame: a fragment shader samples it
    sample(p.tex, p.pg.tex, OUT, 12);
    let page = p.page_kick();
    // the frame samples its own attachment in the vertex stage
    sample(vs_samples, own.0, OUT, 15);
    flush();
    names_are_earlier_kicks();
    let out = kick_of(OUT);
    assert!(page.fence < out.fence);
    assert!(out.draws.ends_with(&[9, 12, 15]), "one frame: {:?}", out.draws);
    assert_eq!(out.k.frag.geom_after, 0, "a kick does not wait for the kick that took its number");
}

/* ---- the mipmap chain ---------------------------------------------------------------- */

fn mipmapped(tex: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR_MIPMAP_LINEAR as GLint);
        glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_LINEAR as GLint);
        glBindTexture(GL_TEXTURE_2D, 0);
    }
}

fn generate_mipmap(tex: GLuint) {
    // SAFETY: plain GL calls.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, tex);
        glGenerateMipmap(GL_TEXTURE_2D);
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", logs());
        glBindTexture(GL_TEXTURE_2D, 0);
    }
}

/// A mipmapped target of `size`.
fn chain_target(size: u32) -> (GLuint, GLuint) {
    let t = texture(size);
    mipmapped(t);
    (t, fbo(t))
}

/// Without the transfer queue (this rig's platform has none): the chain is
/// render kicks after the one that rendered level 0, all in flight, and the
/// reader's geometry waits for the last of them.
#[cfg(not(feature = "pvr-tq-mipmap"))]
#[test]
fn a_chain_made_by_later_kicks_makes_the_reader_name_the_chains_last_kick() {
    let s = scene();
    let small = chain_target(SMALL);
    settle();
    render(&s, small, SMALL, 3);
    generate_mipmap(small.0);
    let before = kicks();
    bind(s.out);
    clear();
    sample(s.vs_samples, small.0, OUT, 9);
    flush();
    names_are_earlier_kicks();
    let out = kick_of(OUT);
    let level0 = kick_of(SMALL).fence;
    let last = before.last().unwrap().fence;
    assert!(last > level0, "the chain is render kicks after level 0's: {before:?}");
    assert!(before.iter().all(|k| k.k.frag.geom_after == 0), "{before:?}");
    assert_eq!(i64::from(out.k.frag.geom_after), last);
    assert_eq!(waits(), [], "nothing waits: {:?}", events());
}

/// A texture no kick rendered level 0 of (its texels were uploaded): the
/// chain's kicks still write its levels.
#[cfg(not(feature = "pvr-tq-mipmap"))]
#[test]
fn the_chain_of_an_uploaded_texture_is_named_too() {
    let s = scene();
    let up = texture(SMALL);
    mipmapped(up);
    let texels = vec![0x40u8; (SMALL * SMALL * 4) as usize];
    // SAFETY: plain GL calls; `texels` holds the image.
    unsafe {
        glBindTexture(GL_TEXTURE_2D, up);
        let (w, p) = (SMALL as GLsizei, texels.as_ptr() as *const core::ffi::c_void);
        glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, w, w, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
    }
    settle();
    generate_mipmap(up);
    let chain = kicks();
    assert!(!chain.is_empty(), "the chain is render kicks: {:?}", logs());
    bind(s.out);
    clear();
    sample(s.vs_samples, up, OUT, 9);
    flush();
    names_are_earlier_kicks();
    assert_eq!(i64::from(kick_of(OUT).k.frag.geom_after), chain.last().unwrap().fence, "{:?}", kicks());
    assert_eq!(waits(), [], "{:?}", events());
}

/// A chain whose kicks have completed is not named, and another texture's
/// chain in flight is not either.
#[cfg(not(feature = "pvr-tq-mipmap"))]
#[test]
fn a_completed_chain_and_another_textures_chain_are_not_named() {
    let s = scene();
    let (small, small2) = (chain_target(SMALL), chain_target(SMALL2));
    settle();
    render(&s, small, SMALL, 3);
    generate_mipmap(small.0);
    flush();
    complete_all();
    // the other target's chain is in flight; the reader samples the first
    render(&s, small2, SMALL2, 3);
    generate_mipmap(small2.0);
    let chain2_last = kicks().last().unwrap().fence;
    bind(s.out);
    clear();
    sample(s.vs_samples, small.0, OUT, 9);
    flush();
    names_are_earlier_kicks();
    assert!(fences().1 < chain2_last, "the other chain is in flight: {:?}", fences());
    assert!(named().iter().all(|n| n.1 == 0), "{:?}", named());
}

/* ---- the chain on the transfer queue -------------------------------------------------- */

#[cfg(feature = "pvr-tq-mipmap")]
mod tq {
    //! The rig's platform with the two transfer queries answered: a chain
    //! is taken, and its blits complete when they are waited for.
    use super::*;
    use core::ffi::c_void;
    use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
    use yakogl::osal::{
        ops, osal_set_ops, OsalOps, OsalPvrTqChain, OsalPvrTqWait, OSAL_QUERY_PVR_TQ_CHAIN, OSAL_QUERY_PVR_TQ_WAIT,
    };

    /// Linux's number, the host build's (src/core/util.rs).
    const EAGAIN: i32 = 11;

    static RIG_OPS: AtomicPtr<OsalOps> = AtomicPtr::new(core::ptr::null_mut());
    /// Chains taken; the transfer fence handed out last, and reached.
    static CHAINS: AtomicU32 = AtomicU32::new(0);
    static SEQ: AtomicU32 = AtomicU32::new(0);
    static DONE: AtomicU32 = AtomicU32::new(0);
    /// Waits for a transfer fence that had to wait.
    static WAITED: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn query(what: u32, out: *mut c_void, out_sz: usize) -> i32 {
        match what {
            OSAL_QUERY_PVR_TQ_CHAIN if out_sz == size_of::<OsalPvrTqChain>() => {
                // SAFETY: the caller's buffer is an OsalPvrTqChain (the size says so).
                let c = unsafe { &mut *(out as *mut OsalPvrTqChain) };
                CHAINS.fetch_add(1, Ordering::Relaxed);
                c.fence = SEQ.fetch_add(c.levels - 1, Ordering::Relaxed) + c.levels - 1;
                0
            }
            OSAL_QUERY_PVR_TQ_WAIT if out_sz == size_of::<OsalPvrTqWait>() => {
                // SAFETY: the caller's buffer is an OsalPvrTqWait (the size says so).
                let w = unsafe { &mut *(out as *mut OsalPvrTqWait) };
                if DONE.load(Ordering::Relaxed) >= w.fence {
                    return 0;
                }
                if w.timeout_us == 0 {
                    return -EAGAIN;
                }
                WAITED.fetch_add(1, Ordering::Relaxed);
                DONE.store(w.fence, Ordering::Relaxed);
                0
            }
            _ => {
                // SAFETY: the rig's table, alive for the process.
                let rig_ops = unsafe { &*RIG_OPS.load(Ordering::Relaxed) };
                // SAFETY: the rig's own query, with the caller's arguments.
                unsafe { rig_ops.query.expect("the rig answers queries")(what, out, out_sz) }
            }
        }
    }

    /// Put the answers in front of the rig's platform (the rig holds the
    /// tests' lock; the next rig installs its own table again).
    fn with_transfer_queue() {
        let rig_ops = ops().expect("the rig set its table");
        RIG_OPS.store(rig_ops as *const OsalOps as *mut OsalOps, Ordering::Relaxed);
        for a in [&CHAINS, &SEQ, &DONE, &WAITED] {
            a.store(0, Ordering::Relaxed);
        }
        let table = Box::leak(Box::new(OsalOps { query: Some(query), ..*rig_ops }));
        // SAFETY: a leaked table; the tests are serialised by the rig's lock.
        unsafe { osal_set_ops(table) };
    }

    /// The chain is on the transfer queue behind the kick that rendered
    /// level 0. The back end lets no render kick out before the chain has
    /// completed (its gate, there before this test), so when the reader's
    /// kick is built its writers have completed and it names nothing: no
    /// command is added.
    #[test]
    fn a_chain_on_the_transfer_queue_has_completed_before_the_reader_so_nothing_is_named() {
        let s = scene();
        with_transfer_queue();
        let small = chain_target(SMALL);
        settle();
        render(&s, small, SMALL, 3);
        generate_mipmap(small.0);
        assert_eq!(CHAINS.load(Ordering::Relaxed), 1, "the chain went to the transfer queue: {:?}", logs());
        assert_eq!(kicks().len(), 1, "level 0's kick and no level kick: {:?}", kicks());
        let level0 = kicks()[0].fence;
        bind(s.out);
        clear();
        sample(s.vs_samples, small.0, OUT, 9);
        flush();
        names_are_earlier_kicks();
        let out = kick_of(OUT);
        assert_eq!(out.k.frag.geom_after, 0, "the writer and its chain completed at the gate");
        assert_eq!(waits(), [Ev::Wait(level0)], "the gate's wait, as before: {:?}", events());
        assert_eq!(WAITED.load(Ordering::Relaxed), 1, "the chain was waited for once");
    }
}
