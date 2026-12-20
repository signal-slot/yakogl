// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An instance the GL core draws on its own (`GlesDraw::instance_id != 0`:
//! an instanced draw whose divisor is above `max_instance_divisor`, drawn
//! instance by instance, src/gl/draw.rs) is refused by the 7.1 table only
//! when its program reads `gl_InstanceID` (issue #26815, refusal 4), as the
//! 4.2 table does (`v3d.vs.uses_iid`, src/v3d/backend.rs). Before, glue71
//! refused every such draw. The check is glue71's, in the step that holds both the
//! draw and its program (`fill71::DrawIn` carries no instance id).
//!
//! Checked on the host, glue71 into `fill71::fill`:
//!
//! * a draw with `instance_id` 2 whose program reads no instance id records;
//! * the same draw with the vertex or the coordinate shader reading it is
//!   refused by name (`GLUE71_REFUSALS[7]`);
//! * an instance 0 (an ordinary draw) records whether or not it reads it.
//!
//! (Mesa clamps the divisor to 0xffff, v3dx_state.c:401-402: attr71's
//! `MAX_DIVISOR`, pinned by tests/v3d71_instanced.rs.)
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_instance_alone
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![allow(dead_code)]
#![cfg(feature = "gpu-v3d")]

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

use backend::*;
use fill71::{ClearQuad, History, Program};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn num(s: &str) -> u64 {
    let s = s.trim().trim_end_matches(['u', 'U', 'l', 'L']);
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).unwrap_or_else(|e| panic!("{s}: {e}")),
        None => s.parse().unwrap_or_else(|e| panic!("{s}: {e}")),
    }
}

/* ---- where the job's buffers sit (job71_check.c's gl mode, as the shapes test) ---- */

const G_SIZE: u32 = 64;
const G_CODE: u32 = 0x200000;
const G_VTX: u32 = 0x300000;
const G_TILE: u32 = 0x400000;
const G_ZS: u32 = 0x2000000;
const fn g_rt(n: u32) -> u32 {
    0x1000000 + n * 0x100000
}

const GL_FLOAT: u32 = 0x1406;
const GL_TRIANGLES: u32 = 4;

/* ---- our programs (tools/v3d/gltest-shaders71/ours_*.h, read as data) ---- */

const OURS_COLOR_UV: &str = include_str!("../tools/v3d/gltest-shaders71/ours_color_uv.h");
const OURS_CLEAR: &str = include_str!("../tools/v3d/gltest-shaders71/ours_clear.h");

struct CHeader {
    defs: BTreeMap<String, u64>,
    lists: BTreeMap<String, Vec<u64>>,
}

fn tokens(t: &str) -> Vec<u64> {
    t.split([',', '{', '}', ' ', '\t']).filter(|s| !s.is_empty()).map(num).collect()
}

fn c_header(text: &str) -> CHeader {
    let mut h = CHeader { defs: BTreeMap::new(), lists: BTreeMap::new() };
    let mut cur: Option<(String, Vec<u64>)> = None;
    for line in text.lines() {
        let t = line.trim();
        if let Some((name, mut v)) = cur.take() {
            if t.starts_with("};") {
                h.lists.insert(name, v);
                continue;
            }
            v.extend(tokens(t));
            cur = Some((name, v));
            continue;
        }
        if let Some(d) = t.strip_prefix("#define ") {
            let Some((n, v)) = d.split_once(' ') else { continue };
            let v = v.split("/*").next().unwrap().trim();
            if v.starts_with('{') {
                h.lists.insert(n.to_string(), tokens(v));
            } else if v.starts_with(|c: char| c.is_ascii_digit()) {
                h.defs.insert(n.to_string(), num(v));
            }
        } else if t.starts_with("static const") && t.ends_with('{') {
            let name = t.split('[').next().unwrap().split_whitespace().last().unwrap();
            cur = Some((name.to_string(), vec![]));
        }
    }
    h
}

impl CHeader {
    fn d(&self, n: &str) -> u32 {
        *self.defs.get(n).unwrap_or_else(|| panic!("{n}")) as u32
    }
    fn b(&self, n: &str) -> bool {
        self.d(n) != 0
    }
}

/// One of our programs as fill71 takes it (tests/v3d71_backend71_shapes.rs
/// `our_program`), the uniform lists leaked to `'static`.
fn our_program(text: &str, p: &str, code: u32) -> Program<'static> {
    let h = c_header(text);
    let lc = p.to_ascii_lowercase();
    let up = p.to_ascii_uppercase();
    let list = |s: &str| -> &'static [uniform71::Word] {
        let n = h.d(&format!("{up}_{}_NUM_UNIFORMS", s.to_ascii_uppercase()));
        let words: Vec<uniform71::Word> = match h.lists.get(&format!("{lc}_{s}_uniforms")) {
            Some(v) => v.chunks(2).map(|c| uniform71::Word { contents: c[0] as u32, data: c[1] as u32 }).collect(),
            None => vec![],
        };
        assert_eq!(words.len(), n as usize, "{p} {s}: the uniform list");
        Box::leak(words.into_boxed_slice())
    };
    let reads = |s: &str| -> [u8; 16] {
        let v = &h.lists[&format!("{up}_{s}_VATTR_SIZES")];
        core::array::from_fn(|i| v[i] as u8)
    };
    let threads = |s: &str| h.d(&format!("{up}_{s}_THREADS"));
    let vdesc = |s: &str, at: u32| record71::VertexDesc {
        prog: record71::ProgramDesc {
            code: at,
            uniforms: 0,
            threads: threads(s),
            single_seg: h.b(&format!("{up}_{s}_SINGLE_SEG")),
            propagate_nans: false,
        },
        vpm_input_size: h.d(&format!("{up}_{s}_VPM_INPUT_SIZE")),
        vpm_output_size: h.d(&format!("{up}_{s}_VPM_OUTPUT_SIZE")),
        min_input_segments: 1,
        min_output_segments: 0,
        uses_vid: h.b(&format!("{up}_{s}_USES_VID")),
        uses_iid: h.b(&format!("{up}_{s}_USES_IID")),
        uses_base_instance: h.b(&format!("{up}_{s}_USES_BIID")),
        uses_base_vertex: false,
        uses_draw_index: false,
    };
    let mut desc = record71::DrawDesc::default();
    desc.fs.prog = record71::ProgramDesc {
        code,
        uniforms: 0,
        threads: threads("FS"),
        single_seg: h.b(&format!("{up}_FS_SINGLE_SEG")),
        propagate_nans: false,
    };
    desc.fs.writes_z = h.b(&format!("{up}_FS_WRITES_Z"));
    desc.fs.disable_ez = h.b(&format!("{up}_FS_DISABLE_EZ"));
    desc.fs.num_varyings = h.d(&format!("{up}_FS_NUM_INPUTS"));
    desc.fs.uses_center_w = h.b(&format!("{up}_FS_USES_CENTER_W"));
    desc.fs.uses_pid = h.b(&format!("{up}_FS_USES_PID"));
    desc.fs.lock_scoreboard_on_first_thrsw = h.b(&format!("{up}_FS_LOCK_SCOREBOARD_ON_FIRST_THRSW"));
    desc.fs.uses_implicit_point_line_varyings = h.b(&format!("{up}_FS_USES_IMPLICIT_POINT_LINE_VARYINGS"));
    desc.vs = vdesc("VS", code + 0x100);
    desc.cs = vdesc("CS", code + 0x200);
    desc.point_size = h.b(&format!("{up}_VS_WRITES_PSIZ"));
    Program {
        desc,
        cs_reads: reads("CS"),
        vs_reads: reads("VS"),
        cs_vcm_cache_size: h.d(&format!("{up}_CS_VCM_CACHE_SIZE")),
        vs_vcm_cache_size: h.d(&format!("{up}_VS_VCM_CACHE_SIZE")),
        separate_segments: h.b(&format!("{up}_VS_SEPARATE_SEGMENTS")) || h.b(&format!("{up}_CS_SEPARATE_SEGMENTS")),
        varyings: fill71::VaryingFlags {
            flat: [h.d(&format!("{up}_FS_FLAT_SHADE_FLAGS")), 0],
            noperspective: [h.d(&format!("{up}_FS_NOPERSPECTIVE_FLAGS")), 0],
            centroid: [h.d(&format!("{up}_FS_CENTROID_FLAGS")), 0],
        },
        discards: h.b(&format!("{up}_FS_USES_DISCARD")),
        fs_uniforms: list("fs"),
        vs_uniforms: list("vs"),
        cs_uniforms: list("cs"),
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

/// gl_test's 40-byte vertex: pos4 +0, colour4 +16, uv2 +32.
static GL_ATTRS: [attr71::Attr; 3] =
    [float_attr(4, 40, G_VTX), float_attr(4, 40, G_VTX + 16), float_attr(2, 40, G_VTX + 32)];
const QUAD_ATTR: attr71::Attr = float_attr(4, 16, G_VTX + 0x100);

fn programs() -> &'static (Program<'static>, Program<'static>) {
    static P: OnceLock<(Program<'static>, Program<'static>)> = OnceLock::new();
    P.get_or_init(|| {
        (our_program(OURS_COLOR_UV, "ours71_color_uv", G_CODE), our_program(OURS_CLEAR, "ours71_clear", G_CODE + 0x300))
    })
}

fn clear_quad() -> ClearQuad<'static> {
    ClearQuad { program: &programs().1, attr: QUAD_ATTR, dummy_addr: G_VTX }
}

/// A one-triangle-list draw into a 64x64 RGBA8 window, as the GL core hands it.
fn draw(instance_id: u32) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.prim = GLES_PRIM_TRIANGLES;
    d.index_count = 6;
    d.instance_count = 1;
    d.instance_id = instance_id;
    d.target_gpu = u64::from(g_rt(0));
    d.target_format = GLES_SURF_RGBA8888;
    (d.target_w, d.target_h, d.target_pitch) = (G_SIZE, G_SIZE, G_SIZE);
    d.target_alpha_bits = 8;
    d
}

fn run(d: &GlesDraw, p: &Program<'_>) -> Result<usize, fill71::Refusal> {
    let f = glue71::frame(d, glue71::DsPlace::default())?;
    let ops = glue71::ops(
        d,
        &f,
        Some(&glue71::DrawInputs {
            program: p,
            attrs: &GL_ATTRS,
            vs_words: &[],
            fs_words: &[],
            dummy_addr: G_VTX,
            oq_addr: 0,
            indices: None,
        }),
    )?;
    let jobs = fill71::fill(&f.framebuffer(G_TILE), record71::BCM2712_D0, &History::NEW, &clear_quad(), &ops)?;
    Ok(jobs.iter().map(|j| j.draws.len()).sum())
}

fn reading(vs: bool, cs: bool) -> Program<'static> {
    let mut p = programs().0.clone();
    (p.desc.vs.uses_iid, p.desc.cs.uses_iid) = (vs, cs);
    p
}

#[test]
fn an_instance_alone_that_reads_no_instance_id_records() {
    assert_eq!(run(&draw(2), &reading(false, false)).unwrap(), 1);
}

#[test]
fn an_instance_alone_that_reads_gl_instanceid_is_refused_by_name() {
    for (vs, cs) in [(true, false), (false, true), (true, true)] {
        let e = run(&draw(2), &reading(vs, cs)).unwrap_err();
        assert_eq!(e.module, "glue71", "vs {vs} cs {cs}");
        assert_eq!(e.reason.as_str(), glue71::GLUE71_REFUSALS[7], "vs {vs} cs {cs}");
        assert!(e.reason.contains("gl_InstanceID"));
    }
}

#[test]
fn an_ordinary_draw_reading_gl_instanceid_records() {
    assert_eq!(run(&draw(0), &reading(true, true)).unwrap(), 1);
}
