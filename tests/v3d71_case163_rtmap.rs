// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test case 163 `drawbuf0` on the V3D 7.1 table: which render target each
//! fragment output reaches. The program (gl_test's mrt3 pair) writes red,
//! green and blue to outputs 0, 1 and 2; the framebuffer has two RGBA8
//! attachments and the draw buffers are {GL_NONE, GL_COLOR_ATTACHMENT1}.
//!
//! On the Pi 5 (tools/cts/log/2026-12-28-pi5-gltest-e2ca75f9-A/, after the
//! tile-size fix) the draw ran but attachment 1 held 0xffff0000, blue:
//! `drawn: attachment 1 green = 0 want 1`. The frame is RT 0 (the GL_NONE
//! slot, no buffer) and RT 1 (attachment 1); the table drew the variant
//! without output 0 (`glue71::rt_drop`) but kept output 2, whose TLB write
//! has no RT of its own in a two-RT job and landed in RT 1 after output 1.
//! ES 3.0 4.2.1 (glDrawBuffers): output `i` goes to draw buffer `i`'s
//! attachment, and an output whose slot is GL_NONE, or that has no slot (`i`
//! at or past the number of draw buffers), is written nowhere; Mesa 26.2.1
//! keys the fragment shader by its `nr_cbufs` colour buffers
//! (v3d_program.c, nir_to_vir.c `vir_emit_tlb_color_write`). Now `rt_drop`
//! leaves out the outputs past the frame's last RT too.
//!
//! * for {NONE, ATT1} the drop is outputs 0 and 2, and the variant writes
//!   RT 1 alone;
//! * the mappings case 106 mrt3 relies on are unchanged ({ATT0, NONE, ATT2}
//!   drops output 1; three draw buffers drop nothing);
//! * case 163's GL calls through the hooked table: the {NONE, ATT1} draw's
//!   record names the code of that variant.
//!
//! The host has no GPU, so the pixels are not read here (the gltest71.sh
//! harness neutralises gl_test's pixel checks).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_case163_rtmap
//! ```
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
// glDrawBuffers is ES 3.0: an ES 2.0 build has no case 163.
#![cfg_attr(feature = "report-es2", allow(dead_code, unused_imports))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{kicks, log_lines, logs_with};
use yakogl::backend::*;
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
use yakogl::v3d::{glue71, record71};

/// gl_test's TW x TH.
const SIZE: u32 = 64;
/// Attachment `n`'s colour image.
const fn g_att(n: u32) -> u64 {
    0x100_0000 + n as u64 * 0x10_0000
}

/// `gl_test_es300_mrt3_vs_src` / `_fs_src`, as tools/shaders/es300 holds them.
const MRT3_VS: &str = include_str!("../tools/shaders/es300/mrt3.vert");
const MRT3_FS: &str = include_str!("../tools/shaders/es300/mrt3.frag");

/// Outputs 0 and 2: {NONE, ATT1}'s hole and the output with no draw buffer.
const DRAWBUF0: u8 = 0b101;

/* ---- the frames ------------------------------------------------------------------- */

/// The GL core's GlesDraw for glDrawBuffers(`list`) on an FBO with RGBA8
/// attachments (src/gl/draw.rs `resolve_targets`): the GL_NONE slots the
/// list starts with are `targets[0].out_shift`, the rest target `k`.
fn core_draw(list: &[Option<u32>]) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    let shift = list.iter().take_while(|s| s.is_none()).count();
    let rest = &list[shift..];
    d.num_targets = 0;
    for (k, slot) in rest.iter().enumerate() {
        d.targets[k] = match slot {
            Some(a) => {
                d.num_targets = k as u8 + 1;
                GlesDrawTarget { gpu: g_att(*a), w: SIZE, h: SIZE, format: GLES_SURF_RGBA8888, out_shift: 0 }
            }
            None => GlesDrawTarget::ZERO,
        };
    }
    d.targets[0].out_shift = shift as u8;
    d.target_gpu = d.targets[0].gpu;
    (d.target_w, d.target_h) = (SIZE, SIZE);
    d.target_format = GLES_SURF_RGBA8888;
    d.target_alpha_bits = 8;
    d.samples = 1;
    d.viewport = [0, 0, SIZE as i32, SIZE as i32];
    d.depth_range = [0.0, 1.0];
    d.color_write = true;
    d.color_mask = 0xf;
    d
}

fn frame(list: &[Option<u32>]) -> glue71::Frame71 {
    glue71::frame(&core_draw(list), glue71::DsPlace::default()).unwrap_or_else(|r| panic!("{list:?}: {r:?}"))
}

/// {NONE, ATT1}: RT 0 has no buffer, RT 1 is attachment 1, and no RT 2.
#[test]
fn drawbuf0_is_rt0_none_and_rt1_attachment_1() {
    let f = frame(&[None, Some(1)]);
    assert_eq!(f.n, 2);
    assert_eq!([u64::from(f.colors[0].address), u64::from(f.colors[1].address)], [0, g_att(1)]);
}

/// The outputs a three-output program leaves out under {NONE, ATT1}: output
/// 0 (GL_NONE) and output 2 (no draw buffer); output 1 is kept for RT 1.
#[test]
fn drawbuf0_drops_outputs_0_and_2() {
    let f = frame(&[None, Some(1)]);
    assert_eq!(glue71::rt_drop(&f, 0b111), DRAWBUF0, "output 1 alone reaches a render target");
    assert_eq!(glue71::rt_drop(&f, 0b011), 0b001, "a program with no output 2 drops output 0 alone");
    assert_eq!(glue71::rt_drop(&f, 0b010), 0, "a program writing output 1 alone runs as linked");
}

/// The mappings of case 106 mrt3 are unchanged, and an output past a full
/// list is written nowhere.
#[test]
fn the_mrt3_mappings_are_unchanged() {
    let hole = frame(&[Some(0), None, Some(2)]);
    let all = frame(&[Some(0), Some(1), Some(2)]);
    assert_eq!(glue71::rt_drop(&hole, 0b111), 0b010, "the hole's output");
    assert_eq!(glue71::rt_drop(&hole, 0b101), 0, "a program not writing the hole needs no variant");
    assert_eq!(glue71::rt_drop(&all, 0b111), 0, "every output has its RT");
    let two = frame(&[Some(0), Some(1)]);
    assert_eq!(glue71::rt_drop(&two, 0b111), 0b100, "output 2 has no draw buffer");
    assert_eq!(glue71::rt_drop(&two, 0b011), 0, "two outputs, two RTs");
    let one = frame(&[Some(0)]);
    assert_eq!(glue71::rt_drop(&one, 0b1), 0, "gl_FragColor on one target runs as linked");
}

/* ---- the variant ------------------------------------------------------------------ */

/// The link of case 163's program at 7.1 with the compile's `rt_drop` key.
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

/// The {NONE, ATT1} variant writes RT 1 alone: output 1, by its index.
#[cfg(not(feature = "report-es2"))]
#[test]
fn the_drawbuf0_variant_writes_rt1_only() {
    let _g = v3d71_table_rig::rig();
    let plain = link_mrt3(0);
    assert_eq!(plain.v3d.fs.rt_mask, 0b111, "the program writes three outputs");
    let v = link_mrt3(DRAWBUF0);
    assert_eq!(v.v3d.linked, 1);
    assert_eq!(v.v3d.fs.rt_mask, 0b010, "output 1 to RT 1, outputs 0 and 2 nowhere");
    assert_ne!(fs_code(&v), fs_code(&link_mrt3(0b001)), "not the variant that keeps output 2");
}

/* ---- the case through the 7.1 table ---------------------------------------------- */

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
    let prog = glCreateProgram();
    glAttachShader(prog, compile(GL_VERTEX_SHADER, MRT3_VS));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, MRT3_FS));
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

/// `case_drawbuf0`'s GL calls (driver/tools/pvrlab/gl_test.c, the reads
/// left out): the {NONE, ATT1} draw's record names the code of the variant
/// without outputs 0 and 2, and the job holds no code of the variant that
/// keeps output 2.
#[cfg(not(feature = "report-es2"))]
#[test]
fn case_163_draws_the_variant_without_outputs_0_and_2() {
    let g = v3d71_table_rig::rig();
    let want = fs_code(&link_mrt3(DRAWBUF0));
    let old = fs_code(&link_mrt3(0b001));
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
        let both = [GL_COLOR_ATTACHMENT0, GL_COLOR_ATTACHMENT1];
        let hole0 = [GL_NONE, GL_COLOR_ATTACHMENT1];
        let prog = link_program();
        let (mut fbo, mut tex) = (0, [0; 2]);
        glGenTextures(2, tex.as_mut_ptr());
        glGenFramebuffers(1, &mut fbo);
        glBindFramebuffer(GL_FRAMEBUFFER, fbo);
        for n in 0..2 {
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
            glFramebufferTexture2D(GL_FRAMEBUFFER, both[n], GL_TEXTURE_2D, tex[n], 0);
        }
        assert_eq!(glCheckFramebufferStatus(GL_FRAMEBUFFER), GL_FRAMEBUFFER_COMPLETE);
        glDrawBuffers(2, both.as_ptr());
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
        no_error("drawbuf0 setup");
        glDrawBuffers(2, hole0.as_ptr());
        glDrawArrays(GL_TRIANGLES, 0, 6);
        no_error("drawbuf0 draw");
        glFinish();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glDeleteFramebuffers(1, &fbo);
        glDeleteTextures(2, tex.as_ptr());
        no_error("drawbuf0 teardown");
    }
    assert_eq!(table71::refused_draws(), 0, "{:?}", logs_with(REFUSAL_PREFIX));
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", log_lines());
    let ks = kicks();
    let job = ks.last().unwrap_or_else(|| panic!("no job: {:?}", log_lines()));
    /* where `code` lies in the job's memory, as GPU addresses */
    let at = |code: &[u8]| -> Vec<u32> {
        let mem = job.mem();
        (0..mem.len().saturating_sub(code.len()))
            .step_by(8)
            .filter(|&o| &mem[o..o + code.len()] == code)
            .map(|o| v3d71_table_rig::GPU_BASE + o as u32)
            .collect()
    };
    /* the fragment code addresses the shader records name (records are
     * 32-byte aligned; the field is in 8-byte units) */
    let fs_field = record71::FIELDS.iter().find(|f| f.name == "Fragment Shader Code Address").unwrap();
    let named = |addr: u32| {
        job.mem().as_chunks::<{ record71::RECORD_SIZE }>().0.iter().any(|rec| {
            let v = (0..fs_field.size)
                .filter(|i| rec[((fs_field.start + i) / 8) as usize] >> ((fs_field.start + i) % 8) & 1 != 0)
                .fold(0u32, |v, i| v | 1 << i);
            v << 3 == addr
        })
    };
    let want_at = at(&want);
    assert!(!want_at.is_empty(), "the draw's job holds the variant without outputs 0 and 2: {:?}", log_lines());
    assert!(want_at.iter().any(|&a| named(a)), "the draw's record names that variant's code");
    assert!(at(&old).iter().all(|&a| !named(a)), "no record names the variant that keeps output 2");
    // SAFETY: the context made above; nothing holds a reference to it.
    unsafe { gl_context_destroy(ctx) };
    drop(g);
}
