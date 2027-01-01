// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 106 (`mrt3`, driver/tools/pvrlab/gl_test.c:14280-14405;
//! dispatch :26007) through the V3D 7.1 table: three RGBA8 attachments, and
//! the draw-buffer list {GL_COLOR_ATTACHMENT0, GL_NONE, GL_COLOR_ATTACHMENT2}
//! with a hole in the middle (gl_test.c:14380-14399).
//!
//! On the Pi 5 (tools/cts/log/2026-12-24-pi5-gltest-0e958d2a-wide/) the
//! plain three-target clear and draw were right, and with the hole:
//!
//! * `mrt3 hole clear attachment 2 = 0xffff0000 want 0xff000000`: the clear
//!   did not reach attachment 2. fill71 counted the GL_NONE RT (no buffer)
//!   as a target the clear leaves alone, so clearplan71 made the clear quad,
//!   whose program writes RT 0 only (table71 `clear_program`'s `rt_mask`
//!   check). Now an RT with no buffer counts as cleared whole: the clear is
//!   the tile clear of RT 0 and RT 2, as Mesa 26.2.1's `v3d_tlb_clear`
//!   skips a NULL colour buffer;
//! * `mrt3 hole draw attachment 0 = 0x00000000 want 0xff0000ff`: the draw
//!   ran the program as linked, which writes output 1 into RT 1, configured
//!   unused (stride 1, no tile buffer: v3d_job71.c, Mesa's NULL cbuf). Mesa
//!   keys the fragment shader by the colour buffers there are
//!   (`fs_key->cbufs`, v3d_program.c `v3d_update_compiled_fs`;
//!   nir_to_vir.c `vir_emit_tlb_color_write` writes no other); now table71
//!   draws the program's variant without the outputs of RTs that have no
//!   buffer (`glue71::rt_drop`, the link's `rt_drop` key, which chain71
//!   takes: `compile_program71_rts`).
//!
//! The host has no GPU, so the pixels are not read here (tools/hostharness/
//! gltest71.sh passes case 106 before and after: its pixel checks report
//! and pass). What is pinned is what the job is told: the clear's plan and
//! colours, the drop mask, the variant's render targets, and that the 7.1
//! table draws the case's GL calls with the variant and no clear quad.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_case106_mrt3
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
// ES 3.0 only: the case links `#version 300 es` shaders, which an ES 2.0 (report-es2) build rejects.
#![cfg(not(feature = "report-es2"))]
#![allow(dead_code)]

/// The GL core's back-end types, as every test reaches them: glue71 reads
/// `crate::backend`.
mod backend {
    pub use yakogl::backend::*;
}

#[path = "../src/v3d/admit71.rs"]
mod admit71;
#[path = "../src/v3d/attr71.rs"]
#[allow(clippy::if_same_then_else)]
mod attr71;
#[path = "../src/v3d/clearplan71.rs"]
mod clearplan71;
#[path = "../src/v3d/draw71.rs"]
mod draw71;
#[path = "../src/v3d/ffi71.rs"]
mod ffi71;
#[path = "../src/v3d/fill71.rs"]
mod fill71;
#[path = "../src/v3d/format71.rs"]
mod format71;
#[path = "../src/v3d/glue71.rs"]
mod glue71;
#[path = "../src/v3d/ident71.rs"]
mod ident71;
#[path = "../src/v3d/limits71.rs"]
mod limits71;
#[path = "../src/v3d/prim71.rs"]
mod prim71;
#[path = "../src/v3d/record71.rs"]
mod record71;
#[path = "../src/v3d/rt71.rs"]
#[allow(clippy::eq_op)]
mod rt71;
#[path = "../src/v3d/uniform71.rs"]
mod uniform71;
#[path = "../src/v3d/zskeep71.rs"]
mod zskeep71;

mod v3d71_table_rig;

use std::ffi::c_void;

use backend::*;
use fill71::{ClearQuad, History, Program};
use v3d71_table_rig::{kicks, log_lines, logs_with};
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy};
use yakogl::gl::draw::*;
use yakogl::gl::framebuffer::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::texture::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::shaderc::online::store;
use yakogl::shaderc::online::v3d::link71::link_sources71;
use yakogl::shaderc::{LodKey, ShcShader};
use yakogl::v3d::table71::{self, REFUSAL_PREFIX};

/// gl_test.c's TW x TH.
const SIZE: u32 = 64;
/// Attachment `n`'s colour image (the glue71 tests' addresses).
const fn g_att(n: u32) -> u32 {
    0x100_0000 + n * 0x10_0000
}
const G_VTX: u32 = 0x30_0000;
const G_TILE: u32 = 0x40_0000;

/// `gl_test_es300_mrt3_vs_src` / `_fs_src` (driver/tools/pvrlab/
/// gl_test_shaders.h:7376-7399), as tools/shaders/es300 holds them.
const MRT3_VS: &str = include_str!("../tools/shaders/es300/mrt3.vert");
const MRT3_FS: &str = include_str!("../tools/shaders/es300/mrt3.frag");

/// RT 1 of {ATT0, NONE, ATT2}.
const HOLE: u8 = 0b010;

/* ---- the GL core's GlesDraw ------------------------------------------------------- */

/// The draw buffers as src/gl/draw.rs `resolve_targets` hands them for
/// glDrawBuffers(`list`) on an FBO with an RGBA8 texture at attachments
/// 0..3 and no draw buffer 0 of GL_NONE: target `k` attachment `k`, `gpu` 0
/// for a GL_NONE slot, `num_targets` the highest written one plus one. With
/// a glClear(GL_COLOR_BUFFER_BIT) to black, `clear_target_mask` the draw
/// buffers that are not GL_NONE (draw.rs `clear_target_mask`).
fn core_clear(list: &[Option<u32>]) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = u64::from(g_att(0));
    (d.target_w, d.target_h) = (SIZE, SIZE);
    d.target_format = GLES_SURF_RGBA8888;
    d.target_alpha_bits = 8;
    d.num_targets = 0;
    for (k, slot) in list.iter().enumerate() {
        d.targets[k] = match slot {
            Some(a) => {
                d.num_targets = k as u8 + 1;
                GlesDrawTarget { gpu: u64::from(g_att(*a)), w: SIZE, h: SIZE, format: GLES_SURF_RGBA8888, out_shift: 0 }
            }
            None => GlesDrawTarget::ZERO,
        };
    }
    d.samples = 1;
    d.viewport = [0, 0, SIZE as i32, SIZE as i32];
    d.depth_range = [0.0, 1.0];
    d.do_clear = true;
    d.clear_color_mask = 0xf;
    d.clear_rgba = [0.0, 0.0, 0.0, 1.0];
    d.clear_depth = 1.0;
    if list.iter().any(Option::is_none) {
        d.clear_target_mask = list.iter().enumerate().filter(|(_, s)| s.is_some()).fold(0, |m, (i, _)| m | 1 << i);
    }
    d.color_write = true;
    d.color_mask = 0xf;
    d
}

const ALL: [Option<u32>; 3] = [Some(0), Some(1), Some(2)];
const WITH_HOLE: [Option<u32>; 3] = [Some(0), None, Some(2)];

/// A clear quad's program fill71 can take. The hole clear must not draw
/// it: a test that sees a clear draw fails whatever the program is.
fn quad_program() -> Program<'static> {
    let mut desc = record71::DrawDesc::default();
    desc.fs.prog =
        record71::ProgramDesc { code: 0x20_0000, uniforms: 0, threads: 4, single_seg: false, propagate_nans: false };
    desc.vs.prog =
        record71::ProgramDesc { code: 0x20_0100, uniforms: 0, threads: 4, single_seg: false, propagate_nans: false };
    desc.cs.prog =
        record71::ProgramDesc { code: 0x20_0200, uniforms: 0, threads: 4, single_seg: false, propagate_nans: false };
    (desc.vs.vpm_input_size, desc.vs.vpm_output_size, desc.vs.min_input_segments) = (1, 1, 1);
    (desc.cs.vpm_input_size, desc.cs.vpm_output_size, desc.cs.min_input_segments) = (1, 1, 1);
    let mut reads = [0u8; attr71::MAX_ATTRS];
    reads[0] = 4;
    Program {
        desc,
        cs_reads: reads,
        vs_reads: reads,
        cs_vcm_cache_size: 1,
        vs_vcm_cache_size: 1,
        separate_segments: false,
        varyings: fill71::VaryingFlags { flat: [0; 2], noperspective: [0; 2], centroid: [0; 2] },
        discards: false,
        fs_uniforms: &[],
        vs_uniforms: &[],
        cs_uniforms: &[],
    }
}

fn clear_quad() -> ClearQuad<'static> {
    let program: &'static Program<'static> = Box::leak(Box::new(quad_program()));
    let quad = attr71::Attr {
        enabled: true,
        components: 4,
        gl_type: attr71::GL_FLOAT,
        normalized: false,
        integer: false,
        stride: 16,
        offset: 0,
        buffer_addr: G_VTX + 0x1000,
        divisor: 0,
        generic: [0, 0, 0, 0x3f80_0000],
        constant_addr: None,
    };
    ClearQuad { program, attr: quad, dummy_addr: G_VTX }
}

/// The clear alone through glue71 and `fill71::fill`: its one job.
fn clear_job(list: &[Option<u32>]) -> (glue71::Frame71, fill71::FilledJob) {
    let d = core_clear(list);
    assert_eq!(glue71::refusal(&d), None);
    let f = glue71::frame(&d, glue71::DsPlace::default()).expect("frame");
    let ops = glue71::ops(&d, &f, None).expect("ops");
    let mut jobs = fill71::fill(&f.framebuffer(G_TILE), record71::BCM2712_D0, &History::NEW, &clear_quad(), &ops)
        .unwrap_or_else(|r| panic!("{list:?}: refused: {}: {}", r.module, r.reason));
    assert_eq!(jobs.len(), 1, "{list:?}: one clear, one job");
    (f, jobs.remove(0))
}

/// Black's tile-clear words on an RGBA8 RT.
fn black_words() -> [u32; 4] {
    let rt = rt71::rt_format71(fill71::GL_RGBA8).unwrap();
    rt71::clear_words71(&rt, rt71::ClearColor::Float([0.0, 0.0, 0.0, 1.0])).unwrap().words
}

/* ---- the clear (gl_test.c:14382-14393) ------------------------------------------ */

/// The frame: RT `n` is draw buffer `n`, the GL_NONE slot configured with no
/// buffer (tests/v3d71_drawbuf_shift.rs's rule, for a hole in the middle).
#[test]
fn the_hole_is_rt1_with_no_buffer() {
    let d = core_clear(&WITH_HOLE);
    let f = glue71::frame(&d, glue71::DsPlace::default()).unwrap();
    assert_eq!(f.n, 3);
    assert_eq!([f.colors[0].address, f.colors[1].address, f.colors[2].address], [g_att(0), 0, g_att(2)]);
    assert_eq!(glue71::clear(&d).unwrap().draw_buffers, 0b101, "the clear lists RT 0 and RT 2");
}

/// The hole clear is the tile clear of RT 0 and RT 2: no clear quad (whose
/// program writes RT 0 alone, so attachment 2 kept its colour on the Pi 5),
/// black in both RTs' clear words, RT 1 neither cleared, loaded nor stored.
#[test]
fn the_hole_clear_is_the_tile_clear_of_attachments_0_and_2() {
    let (_, job) = clear_job(&WITH_HOLE);
    assert!(job.draws.is_empty(), "no clear quad: {} draw(s)", job.draws.len());
    let black = black_words();
    assert_eq!(job.clear.color[0], black, "RT 0 (attachment 0) is cleared to black");
    assert_eq!(job.clear.color[2], black, "RT 2 (attachment 2) is cleared to black");
    assert_eq!(job.clear.color[1], [0; 4], "RT 1 has no buffer: no clear colour");
    assert_eq!(job.clear.load_rts, 0, "nothing is loaded");
    assert_eq!(job.target.rt[1].address, 0, "RT 1 is configured unused");
    assert!(job.after.colors[0] && job.after.colors[2], "attachments 0 and 2 are stored");
    assert!(!job.after.colors[1], "RT 1 holds nothing");
}

/// The plain three-target clear, which passed on the board, is unchanged:
/// the tile clear of all three.
#[test]
fn the_plain_clear_is_the_tile_clear_of_all_three() {
    let (_, job) = clear_job(&ALL);
    assert!(job.draws.is_empty());
    for (n, color) in job.clear.color[..3].iter().enumerate() {
        assert_eq!(*color, black_words(), "RT {n}");
    }
}

/// A clear that needs the quad (a partial colour mask) over the hole still
/// is one: the hole does not make a masked clear whole.
#[test]
fn a_masked_hole_clear_is_still_the_quad() {
    let mut d = core_clear(&WITH_HOLE);
    d.clear_color_mask = 0x3;
    let f = glue71::frame(&d, glue71::DsPlace::default()).unwrap();
    let ops = glue71::ops(&d, &f, None).unwrap();
    let jobs = fill71::fill(&f.framebuffer(G_TILE), record71::BCM2712_D0, &History::NEW, &clear_quad(), &ops)
        .unwrap_or_else(|r| panic!("refused: {}: {}", r.module, r.reason));
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].draws.len(), 1, "the clear quad");
    assert!(jobs[0].draws[0].is_clear);
    assert_eq!(jobs[0].clear.color, [[0; 4]; ffi71::V3D_JOB71_MAX_RTS], "no tile clear");
}

/* ---- the draw (gl_test.c:14394-14402) ------------------------------------------- */

/// The outputs the draw must leave out: the hole's, and none of a full list.
#[test]
fn the_draw_drops_the_holes_output() {
    let hole = glue71::frame(&core_clear(&WITH_HOLE), glue71::DsPlace::default()).unwrap();
    let all = glue71::frame(&core_clear(&ALL), glue71::DsPlace::default()).unwrap();
    assert_eq!(glue71::rt_drop(&hole, 0b111), HOLE, "output 1 has no buffer");
    assert_eq!(glue71::rt_drop(&hole, 0b101), 0, "a program not writing it needs no variant");
    assert_eq!(glue71::rt_drop(&all, 0b111), 0, "every output has its RT");
    /* {NONE, ATT1} (gl_test 163): RT 0 is the hole */
    let mut lead = core_clear(&[Some(1)]);
    lead.targets[0].out_shift = 1;
    lead.target_gpu = u64::from(g_att(1));
    let f = glue71::frame(&lead, glue71::DsPlace::default()).unwrap();
    assert_eq!(glue71::rt_drop(&f, 0b011), 0b001, "the leading GL_NONE slot's output");
}

/// The link of case 106's program at 7.1 (`link_sources71`) with the
/// compile's `rt_drop` key: the variant writes RT 0 and RT 2 and not RT 1;
/// without the key it writes all three.
fn link_mrt3(drop: u8) -> ShcShader {
    let _keep = store::begin_keep().expect("keep");
    let old = yakogl::shaderc::set_compile_rt_drop(drop);
    let sh = store::with_scratch(|a| {
        link_sources71(MRT3_VS.as_bytes(), None, LodKey::NONE, MRT3_FS.as_bytes(), &[], a, store::keep()).map(|r| r.0)
    })
    .expect("scratch");
    yakogl::shaderc::set_compile_rt_drop(old);
    sh.unwrap_or_else(|e| panic!("link71 with rt_drop {drop:#x}: {e:?}"))
}

/// The fragment program's code bytes of a linked program.
fn fs_code(sh: &ShcShader) -> Vec<u8> {
    let f = &sh.v3d.fs;
    // SAFETY: a linked program's code is `usc_dw` dwords at `usc`.
    let all = unsafe { core::slice::from_raw_parts(sh.usc as *const u8, sh.usc_dw as usize * 4) };
    all[f.code_off as usize..(f.code_off + f.code_bytes) as usize].to_vec()
}

#[test]
fn the_variant_writes_rt0_and_rt2_only() {
    let _g = v3d71_table_rig::rig();
    let plain = link_mrt3(0);
    assert_eq!(plain.v3d.fs.rt_mask, 0b111, "the program writes three outputs");
    let v = link_mrt3(HOLE);
    assert_eq!(v.v3d.linked, 1);
    assert_eq!(v.v3d.fs.rt_mask, 0b101, "the variant leaves output 1 out");
    assert_ne!(fs_code(&v), fs_code(&plain), "the variant is other code");
}

/* ---- the case through the 7.1 table ---------------------------------------------- */

/// `link_program(gl_test_es300_mrt3_vs_src, gl_test_es300_mrt3_fs_src)`.
unsafe fn link_program() -> GLuint {
    let compile = |ty: GLenum, src: &str| {
        let src = format!("{src}\0");
        let s = glCreateShader(ty);
        let p = src.as_ptr() as *const GLchar;
        glShaderSource(s, 1, &p, core::ptr::null());
        glCompileShader(s);
        let mut ok: GLint = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        assert_ne!(ok, 0, "shader {ty:#x} did not compile: {:?}", log_lines());
        s
    };
    let vs = compile(GL_VERTEX_SHADER, MRT3_VS);
    let fs = compile(GL_FRAGMENT_SHADER, MRT3_FS);
    let prog = glCreateProgram();
    glAttachShader(prog, vs);
    glAttachShader(prog, fs);
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    prog
}

fn no_error(what: &str) {
    // SAFETY: a plain GL call.
    let e = unsafe { glGetError() };
    assert_eq!(e, GL_NO_ERROR, "{what}: {:?}", log_lines());
}

/// `case_mrt3`'s GL calls (gl_test.c:14308-14405; the glReadPixels left out:
/// nothing renders on the host): every one goes through with no GL error and
/// no refusal; no clear of the case needs the clear quad (the plain clear
/// and the hole clear are tile clears, so the clear program is never
/// built); and the hole draw's job runs the variant without output 1: its
/// fragment code is in the memory the job reads.
#[test]
fn case_106_through_the_table_draws_the_variant_and_no_clear_quad() {
    let g = v3d71_table_rig::rig();
    /* the variant table71 must upload, linked here before the context */
    let want = fs_code(&link_mrt3(HOLE));
    let plain = fs_code(&link_mrt3(0));
    assert_eq!(yakogl::backend::init(), 0, "{:?}", log_lines());
    // SAFETY: the rig's OSAL and table are installed; its lock makes this the
    // only context; every GL call below runs with it current.
    let ctx = unsafe { gl_context_create(SIZE, SIZE) };
    assert!(!ctx.is_null());
    unsafe {
        let quad: [[f32; 4]; 6] = [
            [-1.0, -1.0, 0.0, 1.0],
            [1.0, -1.0, 0.0, 1.0],
            [-1.0, 1.0, 0.0, 1.0],
            [1.0, -1.0, 0.0, 1.0],
            [1.0, 1.0, 0.0, 1.0],
            [-1.0, 1.0, 0.0, 1.0],
        ];
        let all = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1, GL_COLOR_ATTACHMENT2];
        let hole = [GL_COLOR_ATTACHMENT0, GL_NONE, GL_COLOR_ATTACHMENT2];
        let prog = link_program();
        let (mut fbo, mut tex) = (0, [0; 3]);
        glGenTextures(3, tex.as_mut_ptr());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for n in 0..3 {
            glBindTexture(GL_TEXTURE_2D, tex[n]);
            glTexImage2D(
                GL_TEXTURE_2D,
                0,
                GL_RGBA as GLint,
                SIZE as GLsizei,
                SIZE as GLsizei,
                0,
                GL_RGBA,
                GL_UNSIGNED_BYTE,
                core::ptr::null(),
            );
            glFramebufferTexture2D(GL_FRAMEBUFFER, all[n], GL_TEXTURE_2D, tex[n], 0);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glDrawBuffers(3, all.as_ptr());
        no_error("mrt3 setup");
        glUseProgram(prog);
        let mut vbo = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            core::mem::size_of_val(&quad) as GLsizeiptr,
            quad.as_ptr() as *const c_void,
            GL_STATIC_DRAW,
        );
        glVertexAttribPointer(0, 4, GL_FLOAT, 0, 16, core::ptr::null());
        glEnableVertexAttribArray(0);
        glDisable(GL_BLEND);
        glViewport(0, 0, SIZE as GLsizei, SIZE as GLsizei);
        glClearColor(128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        no_error("mrt3 plain");
        glDrawBuffers(3, hole.as_ptr());
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glFinish();
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glFinish();
        no_error("mrt3 hole");
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(3, tex.as_ptr());
        no_error("mrt3 teardown");
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", log_lines());
    assert!(logs_with("clear program built").is_empty(), "a clear of the case took the clear quad: {:?}", log_lines());
    let ks = kicks();
    assert_eq!(ks.len(), 4, "one job per glFinish: {:?}", log_lines());
    /* where `code` lies in a job's memory, as GPU addresses */
    let at = |k: &v3d71_table_rig::Kick, code: &[u8]| -> Vec<u32> {
        let mem = k.mem();
        (0..mem.len().saturating_sub(code.len()))
            .step_by(8)
            .filter(|&o| &mem[o..o + code.len()] == code)
            .map(|o| v3d71_table_rig::GPU_BASE + o as u32)
            .collect()
    };
    /* the fragment code addresses the shader records in a job's memory name
     * (records are 32-byte aligned; the field is in 8-byte units) */
    let fs_field = record71::FIELDS.iter().find(|f| f.name == "Fragment Shader Code Address").unwrap();
    let named = |k: &v3d71_table_rig::Kick, addr: u32| {
        k.mem().as_chunks::<{ record71::RECORD_SIZE }>().0.iter().any(|rec| {
            let v = (0..fs_field.size)
                .filter(|i| rec[((fs_field.start + i) / 8) as usize] >> ((fs_field.start + i) % 8) & 1 != 0)
                .fold(0u32, |v, i| v | 1 << i);
            v << 3 == addr
        })
    };
    let (plain_job, hole_job) = (&ks[1], &ks[3]);
    let plain_at = at(plain_job, &plain);
    assert!(!plain_at.is_empty(), "the plain draw's job holds the program's code");
    assert!(plain_at.iter().any(|&a| named(plain_job, a)), "the plain draw runs the program as linked");
    assert!(at(plain_job, &want).is_empty(), "no variant before the hole");
    let want_at = at(hole_job, &want);
    assert_eq!(want_at.len(), 1, "the table uploaded the variant once");
    assert!(named(hole_job, want_at[0]), "the hole draw's record names the variant's code");
    // SAFETY: the context made above; nothing holds a reference to it.
    unsafe { gl_context_destroy(ctx) };
    drop(g);
}
