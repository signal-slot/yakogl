// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Gap G1 of docs/notes/v3d71-fragops.md section 3: the C job's `Z updates
//! enable` follows the draw's depth configuration as Mesa's does.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_job71_cfgbits
//! ```
//!
//! fill71 hands the C builder (driver/src/v3d/v3d_job71.c, which writes
//! `CFG_BITS` from `depth_writemask`) one `V3dJob71State` per draw. Mesa's
//! v3d driver emits `Z updates enable` as `depth_writemask` with the depth
//! test on (v3dx_emit.c), and the state tracker leaves `depth_writemask` 0
//! under `GL_EQUAL`. So a `GL_EQUAL` draw with the depth mask on gives 0, a
//! `GL_LESS` draw with the mask on gives 1, and a `GL_LESS` draw with the
//! mask off gives 0. The state is what the builder reads; the packet bytes
//! themselves are compared with Mesa's clifs by tests/v3d71_job71_fixed.rs's
//! harness.
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![allow(dead_code)]
#![cfg(feature = "gpu-v3d")]

#[path = "../src/v3d/admit71.rs"]
mod admit71;
#[path = "../src/v3d/attr71.rs"]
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
#[path = "../src/v3d/ident71.rs"]
mod ident71;
#[path = "../src/v3d/limits71.rs"]
mod limits71;
#[path = "../src/v3d/prim71.rs"]
mod prim71;
#[path = "../src/v3d/record71.rs"]
mod record71;
#[path = "../src/v3d/rt71.rs"]
mod rt71;
#[path = "../src/v3d/uniform71.rs"]
mod uniform71;
#[path = "../src/v3d/zskeep71.rs"]
mod zskeep71;

use ffi71::*;
use fill71::{ClearQuad, ColorBuffer, DrawIn, DsBuffer, Framebuffer, History, Op, Program};

const G_SIZE: u32 = 64;
const G_CODE: u32 = 0x200000;
const G_VTX: u32 = 0x300000;
const G_TILE: u32 = 0x400000;
const G_ZS: u32 = 0x2000000;
const G_RT0: u32 = 0x1000000;
const GL_FLOAT: u32 = 0x1406;
const GL_TRIANGLES: u32 = 4;

fn vdesc(code: u32, out: u32) -> record71::VertexDesc {
    record71::VertexDesc {
        prog: record71::ProgramDesc { code, uniforms: 0, threads: 4, single_seg: true, propagate_nans: false },
        vpm_input_size: 0,
        vpm_output_size: out,
        min_input_segments: 1,
        min_output_segments: 0,
        ..Default::default()
    }
}

fn reads(r: &[u8]) -> [u8; 16] {
    let mut a = [0u8; 16];
    a[..r.len()].copy_from_slice(r);
    a
}

fn program() -> Program<'static> {
    let mut desc = record71::DrawDesc::default();
    desc.fs.prog =
        record71::ProgramDesc { code: G_CODE, uniforms: 0, threads: 4, single_seg: false, propagate_nans: false };
    desc.fs.num_varyings = 6;
    desc.fs.uses_center_w = true;
    desc.vs = vdesc(G_CODE + 0x100, 2);
    desc.cs = vdesc(G_CODE + 0x200, 1);
    Program {
        desc,
        cs_reads: reads(&[4]),
        vs_reads: reads(&[4, 4, 2]),
        cs_vcm_cache_size: 4,
        vs_vcm_cache_size: 4,
        separate_segments: false,
        varyings: Default::default(),
        discards: false,
        fs_uniforms: &[],
        vs_uniforms: &[],
        cs_uniforms: &[],
    }
}

const fn float_attr(components: u32, stride: u64, addr: u32) -> attr71::Attr {
    attr71::Attr {
        enabled: true,
        components,
        gl_type: GL_FLOAT,
        normalized: false,
        integer: false,
        stride,
        offset: 0,
        buffer_addr: addr,
        divisor: 0,
        generic: [0, 0, 0, 0x3f80_0000],
        constant_addr: None,
    }
}

static ATTRS: [attr71::Attr; 3] =
    [float_attr(4, 40, G_VTX), float_attr(4, 40, G_VTX + 16), float_attr(2, 40, G_VTX + 32)];

/// One depth-tested draw on the 64x64 window (RGBA8 and D24S8): the
/// `V3dJob71State` fill71 hands the C builder.
fn state_of(func: draw71::Compare, write: bool) -> V3dJob71State {
    let prog = program();
    let quad_prog = program();
    let mut st = draw71::DrawState::gl_default(G_SIZE, G_SIZE, false, 1);
    st.viewport = [0.0, 0.0, G_SIZE as f32, G_SIZE as f32];
    st.depth_test = true;
    st.depth_func = func;
    st.depth_write = write;
    let ops = [Op::Draw(Box::new(DrawIn {
        state: st,
        line_width: 1.0,
        blend_color: [0.0; 4],
        program: &prog,
        attrs: &ATTRS,
        dummy_addr: G_VTX,
        prim: prim71::Draw::arrays(GL_TRIANGLES, 0, 6),
        vs_words: &[],
        fs_words: &[],
        oq_addr: 0,
    }))];
    let colors = [ColorBuffer {
        gl_format: fill71::GL_RGBA8,
        address: G_RT0,
        memory_format: V3D_MEMORY_FORMAT_UIF_NO_XOR,
        height_in_ub_or_stride: 8,
    }];
    let ds = Some(DsBuffer {
        gl_format: fill71::GL_DEPTH24_STENCIL8,
        address: G_ZS,
        memory_format: V3D_MEMORY_FORMAT_UIF_NO_XOR,
        height_in_ub: 8,
        stencil_address: 0,
    });
    let fb = Framebuffer { width: G_SIZE, height: G_SIZE, tile_alloc: G_TILE, flip_y: false, colors: &colors, ds };
    let quad = ClearQuad { program: &quad_prog, attr: float_attr(3, 36, G_VTX + 0x100), dummy_addr: G_VTX };
    let jobs = fill71::fill(&fb, record71::BCM2712_D0, &History::NEW, &quad, &ops).expect("the draw fills");
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].draws.len(), 1);
    jobs[0].draws[0].state
}

#[test]
fn z_updates_follow_the_depth_config() {
    use draw71::Compare::{Equal, Less};
    // GL_EQUAL, depth mask on: Mesa's Z updates enable is 0 (G1).
    let s = state_of(Equal, true);
    assert!(s.depth_enabled && !s.depth_writemask, "GL_EQUAL with the mask on writes no Z");
    // GL_LESS, depth mask on: 1.
    let s = state_of(Less, true);
    assert!(s.depth_enabled && s.depth_writemask, "GL_LESS with the mask on writes Z");
    // GL_LESS, depth mask off: 0.
    let s = state_of(Less, false);
    assert!(s.depth_enabled && !s.depth_writemask, "GL_LESS with the mask off writes no Z");
}
