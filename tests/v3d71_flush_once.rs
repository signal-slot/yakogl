// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A flush of the V3D 7.1 table walks its queue once and hands out each job
//! as it closes (src/v3d/fill71.rs `Walk`, src/v3d/table71.rs
//! `rec::flush_lent`; issue #34069). Until then the flush filled the whole
//! queue from the start once for every job, and once more to find the end.
//!
//! Two levels:
//!
//! * the table: the same GL calls run twice through `yakogl_backend_v3d71`,
//!   with the walk and with the old route (`table71::flush_check`, which
//!   keeps it for this comparison), and everything submitted must be equal
//!   byte for byte: each kick's descriptor and the whole GPU memory as the
//!   submit found it (the binning, render and indirect lists, the staged
//!   arrays and quads, the texture records), the kicks' order, the waits, the
//!   refusals and the log. For the walk, each flush visits each of its
//!   operations once; the old route's visits are counted too, so the counter
//!   is known to see a queue walked once per job;
//! * the fill alone: `Walk` against `fill_each` stopped at job 0, 1, 2, ...,
//!   with a refusal and a full scratch behind jobs already handed.
//!
//! The draw path submits the queue before a whole clear behind draws, so a
//! flush of the product is one job. The queues of several jobs here are made
//! with `flush_check::Mode::join`, which lets such a clear join the queue.
//!
//! The OSAL is the mock of tests/v3d71_table_rig/mod.rs and the C builder
//! the real driver/src/v3d/v3d_job71.c.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(feature = "host-test", feature = "gpu-v3d71", feature = "shaderc-online", feature = "no-shader-table"))]

mod v3d71_table_rig;

use core::ffi::c_void;

use v3d71_table_rig::{kicks, log_lines, logs_with, osal_counts, rig, set_draws_per_job, Kick};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy};
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::table71::flush_check::{self, Flush, Mode};
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};
use yakogl::v3d::{attr71, draw71, fill71, prim71, record71, uniform71};

const W: GLsizei = 64;
const ALL: GLbitfield = GL_COLOR_BUFFER_BIT | GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT;

const VS: &str = "attribute vec4 a_pos;\nvarying vec2 v_uv;\n\
                  void main() { gl_Position = a_pos; v_uv = a_pos.xy; }\n\0";
const FS: &str = "precision mediump float;\nuniform vec4 u_c;\nvarying vec2 v_uv;\n\
                  void main() { gl_FragColor = u_c + vec4(v_uv, 0.0, 1.0); }\n\0";
const FS_TEX: &str = "precision mediump float;\nuniform sampler2D u_a;\nvarying vec2 v_uv;\n\
                      void main() { gl_FragColor = texture2D(u_a, v_uv); }\n\0";
/// A uniform array read at an index the shader computes: refused when the
/// draw is filled (uniform71).
const FS_INDEXED: &str = "precision mediump float;\nuniform vec4 u_w[96];\nvarying vec2 v_uv;\n\
                          void main() {\n  vec4 c = vec4(v_uv, 0.0, 1.0);\n\
                          \x20 for (int i = 0; i < 96; i++) c += u_w[i];\n  gl_FragColor = c;\n}\n\0";

/* ---- the table ------------------------------------------------------------------------ */

unsafe fn program(fs: &str) -> GLuint {
    let compile = |ty: GLenum, src: &str| {
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        s
    };
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    prog
}

unsafe fn texture(value: u8) -> GLuint {
    let texels = vec![value; (W * W * 4) as usize];
    let mut t: GLuint = 0;
    glGenTextures(1, &mut t);
    glBindTexture(GL_TEXTURE_2D, t);
    let p = texels.as_ptr() as *const c_void;
    glTexImage2D(GL_TEXTURE_2D, 0, GL_RGBA as GLint, W, W, 0, GL_RGBA, GL_UNSIGNED_BYTE, p);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_NEAREST as GLint);
    glTexParameteri(GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_NEAREST as GLint);
    t
}

/// One `glDrawArrays` the table takes.
unsafe fn draw(what: &str) {
    let refused = table71::refused_draws();
    glDrawArrays(GL_TRIANGLES, 0, 3);
    assert_eq!(glGetError(), GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert_eq!(table71::refused_draws(), refused, "{what}: {:?}", logs_with(REFUSAL_PREFIX));
}

unsafe fn colour(prog: GLuint, r: f32) {
    glUniform4f(glGetUniformLocation(prog, c"u_c".as_ptr()), r, 0.5, 0.0, 1.0);
}

/// A clear the tile buffer cannot do: a clear quad.
unsafe fn scissored_clear(mask: GLbitfield) {
    glEnable(GL_SCISSOR_TEST);
    glScissor(4, 4, 16, 16);
    glClear(mask);
    glDisable(GL_SCISSOR_TEST);
}

/// What one run of a scenario left.
struct Run {
    kicks: Vec<Kick>,
    waits: u32,
    refused: u32,
    /// The table's own lines.
    log: Vec<String>,
    flushes: Vec<Flush>,
}

/// `scenario` on a fresh OSAL, table and context (a triangle in a buffer
/// object bound), ended by `glFinish`.
fn run(budget: u32, mode: Mode, scenario: unsafe fn()) -> Run {
    let _rig = rig();
    set_draws_per_job(budget);
    assert_eq!(backend::init(), 0, "{:?}", log_lines());
    // SAFETY: the OSAL and the table are installed, and the rig's lock makes
    // this the only context, current until it is destroyed.
    unsafe {
        let ctx = gl_context_create(W as u32, W as u32);
        assert!(!ctx.is_null());
        let v: [f32; 6] = [-1.0, -1.0, 1.0, -1.0, 0.0, 1.0];
        let mut vbo: GLuint = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        let bytes = core::mem::size_of_val(&v) as GLsizeiptr;
        glBufferData(GL_ARRAY_BUFFER, bytes, v.as_ptr() as *const c_void, GL_STATIC_DRAW);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 8, core::ptr::null());
        glEnableVertexAttribArray(0);
        flush_check::switch(Some(mode));
        scenario();
        glFinish();
        let flushes = flush_check::flushes();
        flush_check::switch(None);
        let (refused, (_, waits)) = (table71::refused_draws(), osal_counts());
        let r = Run { kicks: kicks(), waits, refused, log: logs_with("yakogl/v3d71: "), flushes };
        gl_context_destroy(ctx);
        r
    }
}

/// Run `scenario` by the walk and by the old route, compare all they
/// submitted, and check the visits. The walk's run is the result.
fn both(budget: u32, join: bool, scenario: unsafe fn()) -> Run {
    let new = run(budget, Mode { join, replay: false }, scenario);
    let old = run(budget, Mode { join, replay: true }, scenario);

    assert!(!new.kicks.is_empty(), "nothing was submitted: {:?}", new.log);
    assert_eq!(new.kicks.len(), old.kicks.len(), "the jobs submitted");
    for (i, (a, b)) in new.kicks.iter().zip(&old.kicks).enumerate() {
        assert_eq!(format!("{:?}", a.kick), format!("{:?}", b.kick), "kick {i}: the descriptor");
        assert_eq!(a.fence, b.fence, "kick {i}: its place in the order");
        assert!(!a.bcl().is_empty() && !a.rcl().is_empty(), "kick {i}: empty lists");
        assert!(a.bcl() == b.bcl(), "kick {i}: the binning list");
        assert!(a.rcl() == b.rcl(), "kick {i}: the render list");
        /* the indirect buffer, the arrays, the quads, the records and all
         * else the job can read */
        let at = a.mem().iter().zip(b.mem()).position(|(x, y)| x != y);
        assert_eq!((at, a.mem().len()), (None, b.mem().len()), "kick {i}: the GPU memory");
        assert_eq!(a.live, b.live, "kick {i}: the allocations");
    }
    assert_eq!((new.waits, new.refused), (old.waits, old.refused), "waits and refusals");
    assert_eq!(new.log, old.log);

    /* the walk: each operation of a flush once, however many jobs */
    assert!(!new.flushes.is_empty());
    assert_eq!(new.flushes.iter().map(|f| f.jobs).sum::<usize>(), new.kicks.len(), "{:?}", new.flushes);
    for f in &new.flushes {
        assert!(f.ops >= f.entries && f.entries != 0, "{f:?}");
        assert_eq!(f.visits, f.ops, "the filler visits each operation of the queue once: {f:?}");
    }
    /* the old route: the same queues and jobs, visited more than once */
    assert_eq!(new.flushes.len(), old.flushes.len());
    for (n, o) in new.flushes.iter().zip(&old.flushes) {
        assert_eq!((n.entries, n.ops, n.jobs), (o.entries, o.ops, o.jobs));
        assert!(o.visits > o.ops, "the counter sees a queue walked once per job: {o:?}");
    }
    new
}

#[test]
fn one_job() {
    unsafe fn scenario() {
        let p = program(FS);
        glUseProgram(p);
        for n in 0..12 {
            colour(p, n as f32 / 12.0);
            match n % 4 {
                1 => glEnable(GL_BLEND),
                2 => glEnable(GL_DEPTH_TEST),
                3 => {
                    glDisable(GL_BLEND);
                    glViewport(n, 0, W - n, W);
                }
                _ => {}
            }
            draw("a draw of the job");
        }
    }
    let r = both(0, false, scenario);
    assert_eq!(r.flushes, [Flush { entries: 12, ops: 12, jobs: 1, visits: 12 }]);
}

/// Clears between draws as the product queues them: quads join the job, a
/// whole clear behind draws submits the queue first.
#[test]
fn clears_between_draws() {
    unsafe fn scenario() {
        let p = program(FS);
        glUseProgram(p);
        colour(p, 0.25);
        glClear(ALL);
        draw("behind the first clear");
        scissored_clear(GL_COLOR_BUFFER_BIT);
        draw("behind a clear quad");
        scissored_clear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        glColorMask(1, 0, 1, 0);
        glClear(GL_COLOR_BUFFER_BIT);
        glColorMask(1, 1, 1, 1);
        glEnable(GL_DEPTH_TEST);
        draw("behind a masked clear");
        glClear(ALL);
        draw("behind a whole clear");
        draw("the last");
    }
    let r = both(0, false, scenario);
    assert_eq!(r.flushes.iter().map(|f| f.jobs).collect::<Vec<_>>(), [1, 1], "{:?}", r.flushes);
    assert_eq!(r.refused, 0, "{:?}", r.log);
}

/// One queue of four jobs: whole clears behind draws, with textured and
/// untextured draws and clear quads in different jobs, so that the jobs'
/// textured draws, quads, history and depth/stencil loads all move.
#[test]
fn several_jobs_in_one_flush() {
    unsafe fn scenario() {
        let (plain, tex) = (program(FS), program(FS_TEX));
        let (a, b) = (texture(0x40), texture(0x80));
        glEnable(GL_DEPTH_TEST);
        glUseProgram(plain);
        colour(plain, 0.1);
        glClear(ALL);
        draw("job 0, untextured");
        glUseProgram(tex);
        glBindTexture(GL_TEXTURE_2D, a);
        draw("job 0, texture a");
        scissored_clear(GL_COLOR_BUFFER_BIT);
        /* the job uses depth: the whole colour clear is a quad of it */
        glClear(GL_COLOR_BUFFER_BIT);
        glBindTexture(GL_TEXTURE_2D, b);
        draw("job 0, texture b");
        glClear(ALL);
        glDisable(GL_DEPTH_TEST);
        draw("job 1, texture b");
        glUseProgram(plain);
        colour(plain, 0.7);
        draw("job 1, untextured");
        /* no draw of job 1 used depth: the clear opens job 2, which then
         * loads the depth job 1 stored */
        glClear(GL_COLOR_BUFFER_BIT);
        glEnable(GL_DEPTH_TEST);
        draw("job 2, untextured");
        scissored_clear(GL_DEPTH_BUFFER_BIT | GL_STENCIL_BUFFER_BIT);
        draw("job 2, behind a quad");
        glClear(ALL);
        glUseProgram(tex);
        glBindTexture(GL_TEXTURE_2D, a);
        draw("job 3, texture a");
        draw("job 3, the last");
    }
    let r = both(0, true, scenario);
    assert_eq!(r.flushes, [Flush { entries: 11, ops: 16, jobs: 4, visits: 16 }]);
    assert_eq!((r.kicks.len(), r.refused), (4, 0), "{:?}", r.log);
}

/// The draw budget splits the frame in the middle, inside a draw call.
#[test]
fn a_split_in_the_middle() {
    unsafe fn scenario() {
        let p = program(FS);
        glUseProgram(p);
        for n in 0..20 {
            colour(p, n as f32 / 20.0);
            if n % 6 == 5 {
                scissored_clear(GL_COLOR_BUFFER_BIT);
            }
            draw("a draw under a budget of 8");
        }
    }
    let r = both(8, false, scenario);
    assert_eq!(r.flushes.iter().map(|f| f.entries).collect::<Vec<_>>(), [8, 8, 7], "{:?}", r.flushes);
}

/// A draw refused in the middle is not in the queue: the flush holds the
/// draws before and behind it, in one job and in several.
#[test]
fn a_refused_draw() {
    unsafe fn scenario() {
        let (p, indexed) = (program(FS), program(FS_INDEXED));
        glUseProgram(p);
        colour(p, 0.3);
        glClear(ALL);
        draw("before the refused draw");
        glUseProgram(indexed);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        let _ = glGetError();
        assert_eq!(table71::refused_draws(), 1, "{:?}", log_lines());
        glUseProgram(p);
        draw("behind the refused draw");
        glClear(ALL);
        draw("behind a whole clear");
    }
    let split = both(0, false, scenario);
    assert_eq!(split.flushes.iter().map(|f| (f.entries, f.jobs)).collect::<Vec<_>>(), [(2, 1), (1, 1)]);
    let joined = both(0, true, scenario);
    assert_eq!(joined.flushes, [Flush { entries: 3, ops: 5, jobs: 2, visits: 5 }]);
    assert_eq!((split.refused, joined.refused), (1, 1));
}

/* ---- the fill alone ------------------------------------------------------------------- */

const CODE: u32 = 0x0020_0000;
const VTX: u32 = 0x0030_0000;

fn prog(fs_uniforms: &[uniform71::Word]) -> fill71::Program<'_> {
    let code = record71::ProgramDesc { code: CODE, threads: 1, single_seg: true, ..Default::default() };
    let vertex = record71::VertexDesc {
        prog: code,
        vpm_input_size: 1,
        vpm_output_size: 1,
        min_input_segments: 1,
        ..Default::default()
    };
    let mut reads = [0u8; attr71::MAX_ATTRS];
    reads[0] = 4;
    fill71::Program {
        desc: record71::DrawDesc {
            fs: record71::FragmentDesc { prog: code, ..Default::default() },
            vs: vertex,
            cs: vertex,
            point_size: false,
        },
        cs_reads: reads,
        vs_reads: reads,
        cs_vcm_cache_size: 1,
        vs_vcm_cache_size: 1,
        separate_segments: false,
        varyings: fill71::VaryingFlags::default(),
        discards: false,
        fs_uniforms,
        vs_uniforms: &[],
        cs_uniforms: &[],
    }
}

fn op_draw<'a>(program: &'a fill71::Program<'a>, attrs: &'a [attr71::Attr], first: u64) -> fill71::Op<'a> {
    fill71::Op::Draw(fill71::boxed(fill71::DrawIn {
        state: draw71::DrawState::gl_default(64, 64, false, 1),
        line_width: 1.0,
        blend_color: [0.0; 4],
        program,
        attrs,
        dummy_addr: VTX,
        prim: prim71::Draw::arrays(GL_TRIANGLES, first, 3),
        vs_words: &[],
        fs_words: &[],
        oq_addr: 0,
    }))
}

/// Every job as text (target, clear, history after, draws), then how the
/// fill ended.
type Told = (Vec<String>, Result<(), fill71::FillEach>);

fn tell(j: &fill71::JobView<'_, '_>) -> String {
    format!("{:?} {:?} {:?} {:?}", j.target, j.clear, j.after, j.draws)
}

/// The walk's jobs and end, and the operations it visited.
fn walked(fb: &fill71::Framebuffer<'_>, q: &fill71::ClearQuad<'_>, ops: &[fill71::Op<'_>], slots: usize) -> Told {
    let mut views = vec![fill71::DrawView::new(); slots];
    let mut told = Vec::new();
    let mut walk = fill71::Walk::begin(fb, &fill71::History::NEW).expect("the framebuffer is filled");
    let end = loop {
        match walk.next_job(fb, record71::BCM2712_D0, q, ops, &mut views) {
            Ok(Some(j)) => {
                told.push(tell(&j.view(&views)));
                /* the table writes into the job's slots (`place_quads`) */
                views[..j.draws].iter_mut().for_each(|v| v.attrs[0].address = 0xdead_0000);
            }
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    (told, end)
}

/// The old flush's: `fill_each` from the start for job 0, 1, 2, ..., stopped
/// once the job is handed.
fn replayed(fb: &fill71::Framebuffer<'_>, q: &fill71::ClearQuad<'_>, ops: &[fill71::Op<'_>], slots: usize) -> Told {
    let mut told = Vec::new();
    loop {
        let mut views = vec![fill71::DrawView::new(); slots];
        let (k, mut seen, mut got) = (told.len(), 0, None);
        let hist = fill71::History::NEW;
        let r = fill71::fill_each(fb, record71::BCM2712_D0, &hist, q, ops, &mut views, |j| {
            seen += 1;
            if seen <= k {
                return Ok(());
            }
            got = Some(tell(j));
            Err(fill71::Refusal { module: "stop", reason: yakogl::v3d::admit71::reason(format_args!("")) })
        });
        match got {
            Some(j) => told.push(j),
            None => return (told, r),
        }
    }
}

#[test]
fn the_walk_hands_the_jobs_of_fill_each() {
    let attr = attr71::Attr { enabled: true, components: 4, stride: 16, buffer_addr: VTX, ..attr71::Attr::disabled() };
    let attrs = [attr];
    let unknown = [uniform71::Word { contents: 0x10004, data: 0 }];
    let (good, bad) = (prog(&[]), prog(&unknown));
    let quad = fill71::ClearQuad { program: &good, attr, dummy_addr: VTX };
    let colors = [fill71::ColorBuffer {
        gl_format: fill71::GL_RGBA8,
        address: 0x0100_0000,
        memory_format: 0,
        height_in_ub_or_stride: 64 * 4,
    }];
    let fb = fill71::Framebuffer {
        width: 64,
        height: 64,
        tile_alloc: 0x0040_0000,
        flip_y: false,
        colors: &colors,
        ds: None,
    };
    let d = |first| op_draw(&good, &attrs, first);
    let whole = || fill71::Op::Clear(fill71::ClearReq::color([0.0, 0.0, 1.0, 1.0]));
    let boxed =
        || fill71::Op::Clear(fill71::ClearReq { scissor: Some([4, 4, 8, 8]), ..fill71::ClearReq::color([1.0; 4]) });
    /* a clear every mask drops */
    let nothing = || fill71::Op::Clear(fill71::ClearReq { color_mask: 0, ..fill71::ClearReq::color([1.0; 4]) });

    /* (operations, scratch slots, jobs, operations visited, how it ends) */
    let cases = [
        ("an empty queue", vec![], 4, 0, 0, "end"),
        ("nothing to do", vec![nothing()], 4, 0, 1, "end"),
        ("one job", vec![whole(), d(0), boxed(), d(3)], 4, 1, 4, "end"),
        ("three jobs", vec![d(0), d(3), whole(), whole(), d(6), whole(), d(9), boxed()], 4, 3, 8, "end"),
        ("a job of a clear alone at the end", vec![d(0), whole()], 4, 2, 2, "end"),
        ("a refusal in the first job", vec![d(0), op_draw(&bad, &attrs, 0), whole()], 4, 0, 2, "refused"),
        ("a refusal behind a job", vec![d(0), whole(), d(3), op_draw(&bad, &attrs, 0), whole()], 4, 1, 4, "refused"),
        ("a scratch full behind a job", vec![d(0), whole(), d(0), d(3), d(6), whole()], 2, 1, 5, "full"),
    ];
    let _rig = rig(); /* the visits are counted for the whole process */
    for (what, ops, slots, jobs, visits, end) in &cases {
        let before = fill71::visits();
        let new = walked(&fb, &quad, ops, *slots);
        let seen = fill71::visits() - before;
        assert_eq!(new, replayed(&fb, &quad, ops, *slots), "{what}");
        assert_eq!((new.0.len(), seen), (*jobs, *visits), "{what}: jobs, operations visited");
        let ended = match &new.1 {
            Ok(()) => "end",
            Err(fill71::FillEach::Refused(_)) => "refused",
            Err(fill71::FillEach::Full { .. }) => "full",
        };
        assert_eq!(ended, *end, "{what}: {:?}", new.1);
    }
}
