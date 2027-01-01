// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `src/v3d/glue71.rs` on a glDrawBuffers list whose draw buffer 0 is
//! GL_NONE (issue #26815, glue71gaps refusal 2): the GL core hands the list
//! from the first draw buffer that writes, `targets[0].out_shift` saying how
//! many it dropped (src/gl/draw.rs `resolve_targets`). glue71 lays the job's
//! render targets out in draw-buffer order, so RT `n` is draw buffer `n` and
//! takes fragment output `n`, as the V3D compiler writes it:
//!
//! * Mesa's rule for a NULL colour buffer (v3dx_rcl.c:783-799, mesa-26.2.1):
//!   the RT is configured unused (stride 1) and never loaded or stored.
//!   Here: address 0 in the job's target (`V3dJob71Target::rt`), which
//!   v3d_job71.c configures as that unused RT (`!t->rt[n].address`), no load
//!   bit, no clear colour, no history;
//! * RT `s + k` is written target `k`, with its own address and format;
//! * the clear's target mask and the per-target colour masks move up by `s`;
//! * the layout equals the 4.2 table's `state::draw_buffer_order` (the same
//!   rule, src/v3d/state.rs), compared field by field;
//! * a list past four render targets stays refused (malformed).
//!
//! Covered lists: {GL_NONE, ATT1} and {GL_NONE, ATT1, GL_NONE, ATT3}, each
//! as a draw with its glClear fused, filled by `fill71::fill`.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_drawbuf_shift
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
use fill71::{ClearQuad, FilledJob, History, Op, Program};
use std::collections::BTreeMap;
use std::sync::OnceLock;

const G_SIZE: u32 = 64;
const G_CODE: u32 = 0x200000;
const G_VTX: u32 = 0x300000;
const G_TILE: u32 = 0x400000;
/// Attachment `n`'s colour image.
const fn g_att(n: u32) -> u32 {
    0x1000000 + n * 0x100000
}

fn num(s: &str) -> u64 {
    let s = s.trim().trim_end_matches(['u', 'U', 'l', 'L']);
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).unwrap_or_else(|e| panic!("{s}: {e}")),
        None => s.parse().unwrap_or_else(|e| panic!("{s}: {e}")),
    }
}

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

/// One of our programs as fill71 takes it (tests/v3d71_glue.rs `our_program`).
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

struct Programs {
    /// gl_shapes.py's `program()` (gl_test's VS and FS).
    color: Program<'static>,
    clear: Program<'static>,
}

fn programs() -> &'static Programs {
    static P: OnceLock<Programs> = OnceLock::new();
    P.get_or_init(|| Programs {
        color: our_program(OURS_COLOR_UV, "ours71_color_uv", G_CODE),
        clear: our_program(OURS_CLEAR, "ours71_clear", G_CODE + 0x300),
    })
}

fn clear_quad() -> ClearQuad<'static> {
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
    ClearQuad { program: &programs().clear, attr: quad, dummy_addr: G_VTX }
}

/* ---- the GL core's draw ---------------------------------------------------------- */

/// glDrawBuffers(`list`) on an FBO with an RGBA8 texture at every attachment
/// the list names, then glClear(COLOR) and a draw (the clear fused), as
/// src/gl/draw.rs `resolve_targets` hands it: the list from its first
/// written draw buffer `s` (`targets[0].out_shift`), target `k` attachment
/// `s + k` or `gpu` 0 for a GL_NONE slot, `num_targets` the highest written
/// one plus one; the frame's own target (`target_*`) is attachment `s`.
fn core_draw(list: &[Option<u32>]) -> GlesDraw {
    let s = list.iter().position(Option::is_some).expect("a written draw buffer");
    let att = list[s].unwrap();
    let mut d = GlesDraw::ZERO;
    d.target_gpu = u64::from(g_att(att));
    (d.target_w, d.target_h) = (G_SIZE, G_SIZE);
    d.target_format = GLES_SURF_RGBA8888;
    d.target_alpha_bits = 8;
    d.num_targets = 0;
    for (k, slot) in list[s..].iter().enumerate() {
        d.targets[k] = match slot {
            Some(a) => {
                d.num_targets = k as u8 + 1;
                GlesDrawTarget {
                    gpu: u64::from(g_att(*a)),
                    w: G_SIZE,
                    h: G_SIZE,
                    format: GLES_SURF_RGBA8888,
                    out_shift: 0,
                }
            }
            None => GlesDrawTarget::ZERO,
        };
    }
    d.targets[0].out_shift = s as u8;
    d.samples = 1;
    d.viewport = [0, 0, G_SIZE as i32, G_SIZE as i32];
    d.depth_range = [0.0, 1.0];
    d.do_clear = true;
    d.clear_color_mask = 0xf;
    d.clear_rgba = [0.25, 0.5, 0.75, 1.0];
    d.clear_depth = 1.0;
    d.instance_count = 1;
    d.line_width = 1.0;
    d.color_write = true;
    d.color_mask = 0xf;
    d.depth_func = 1;
    (d.stencil_func, d.stencil_cmp_mask, d.stencil_write_mask) = (7, 0xff, 0xff);
    (d.stencil_back_func, d.stencil_back_cmp_mask, d.stencil_back_write_mask) = (7, 0xff, 0xff);
    for op in [
        &mut d.stencil_sfail,
        &mut d.stencil_dpfail,
        &mut d.stencil_dppass,
        &mut d.stencil_back_sfail,
        &mut d.stencil_back_dpfail,
        &mut d.stencil_back_dppass,
    ] {
        *op = GLES_SOP_KEEP;
    }
    d.cull = GLES_CULL_NONE;
    for (k, (comps, off)) in [(4u8, 0u32), (4, 16), (2, 32)].into_iter().enumerate() {
        d.attribs[k] = GlesAttrib {
            vi_reg: k as u8,
            components: comps,
            format: GLES_ATTRIBF_FLOAT32,
            stride: 40,
            offset: off,
            buffer_gpu: u64::from(G_VTX),
            ..GlesAttrib::ZERO
        };
    }
    d.num_attribs = 3;
    d.prim = GLES_PRIM_TRIANGLES;
    d.index_count = 6;
    d
}

const NONE_ATT1: [Option<u32>; 2] = [None, Some(1)];
const NONE_ATT1_NONE_ATT3: [Option<u32>; 4] = [None, Some(1), None, Some(3)];

/// The draw through glue71 and `fill71::fill`: its one job.
fn fill(d: &GlesDraw) -> Result<(glue71::Frame71, FilledJob), fill71::Refusal> {
    if let Some(r) = glue71::refusal(d) {
        return Err(r);
    }
    let f = glue71::frame(d, glue71::DsPlace::default())?;
    let attrs = glue71::attrs(d, &[])?;
    let input = glue71::DrawInputs {
        program: &programs().color,
        attrs: &attrs,
        vs_words: &[],
        fs_words: &[],
        dummy_addr: G_VTX,
        oq_addr: 0,
        indices: None,
    };
    let ops: Vec<Op<'_>> = glue71::ops(d, &f, Some(&input))?;
    let mut jobs = fill71::fill(&f.framebuffer(G_TILE), record71::BCM2712_D0, &History::NEW, &clear_quad(), &ops)?;
    assert_eq!(jobs.len(), 1, "one draw, one job");
    Ok((f, jobs.remove(0)))
}

/// Draw buffer `n` of `list` as the job must hold it: Mesa's unused RT
/// (no buffer) for GL_NONE, the attachment's image otherwise.
fn expected_rt(list: &[Option<u32>], n: usize) -> u32 {
    list.get(n).copied().flatten().map_or(0, g_att)
}

fn check_layout(list: &[Option<u32>]) {
    let d = core_draw(list);
    let (f, job) = fill(&d).unwrap_or_else(|r| panic!("{list:?} refused: {}: {}", r.module, r.reason));
    let rts = list.len();
    assert_eq!(f.n, rts, "{list:?}: one RT per draw buffer up to the last written one");
    assert_eq!(job.target.rts as usize, rts, "{list:?}: the job configures every draw buffer's RT");
    for n in 0..rts {
        let want = expected_rt(list, n);
        assert_eq!(f.colors[n].address, want, "{list:?}: frame RT {n} is draw buffer {n}");
        assert_eq!(job.target.rt[n].address, want, "{list:?}: job RT {n} is draw buffer {n}");
        if want == 0 {
            /* Mesa's NULL cbuf: configured unused, never loaded, cleared or
             * stored; v3d_job71.c writes it for address 0 */
            assert_eq!(job.clear.load_rts & (1 << n), 0, "{list:?}: RT {n} is not loaded");
            assert_eq!(job.clear.color[n], [0; 4], "{list:?}: RT {n} gets no clear colour");
            assert!(!job.after.colors[n], "{list:?}: RT {n} holds nothing after the job");
        } else {
            assert_eq!(f.colors[n].gl_format, fill71::GL_RGBA8);
            assert_eq!(job.clear.load_rts & (1 << n), 0, "{list:?}: RT {n} is cleared, not loaded");
            assert!(job.after.colors[n], "{list:?}: RT {n} is stored");
        }
    }
    /* the glClear: a GL_NONE RT holds nothing a clear could keep, so
     * fill71 counts it as cleared whole and the clear is the tile clear of
     * the written RTs (Mesa's v3d_tlb_clear skips a NULL cbuf), then the
     * draw. Until gl_test 106 on the Pi 5 it was the clear quad, whose
     * program writes RT 0 only (tests/v3d71_case106_mrt3.rs). */
    assert_eq!(job.draws.len(), 1, "{list:?}: the draw alone, no clear quad");
    assert!(!job.draws[0].is_clear, "{list:?}");
    for (n, color) in job.clear.color[..rts].iter().enumerate() {
        let cleared = *color != [0; 4];
        assert_eq!(cleared, expected_rt(list, n) != 0, "{list:?}: RT {n}'s TLB clear colour");
    }
    for (n, rt) in job.target.rt.iter().enumerate().skip(rts) {
        assert_eq!(rt.address, 0, "{list:?}: no RT {n}");
    }
}

#[test]
fn none_att1_draws_into_rt1() {
    check_layout(&NONE_ATT1);
}

#[test]
fn none_att1_none_att3_draws_into_rt1_and_rt3() {
    check_layout(&NONE_ATT1_NONE_ATT3);
}

/// glue71's layout is the 4.2 table's `state::draw_buffer_order`: the same
/// draw buffer at every RT, the same clear target mask and per-target colour
/// masks.
#[test]
fn the_layout_is_state_draw_buffer_order() {
    use yakogl::v3d::state::draw_buffer_order;
    for list in [&NONE_ATT1[..], &NONE_ATT1_NONE_ATT3[..]] {
        let mut d = core_draw(list);
        d.per_target_mask = true;
        d.target_color_mask = [0xf, 0x7, 0x3, 0x1];
        for clear_mask in [0u8, 1, 0x80, 0x5] {
            d.clear_target_mask = clear_mask;
            let o = draw_buffer_order(&d).expect("a shifted list");
            let f = glue71::frame(&d, glue71::DsPlace::default()).unwrap();
            assert_eq!(f.n, o.num_targets as usize, "{list:?}");
            for n in 0..f.n {
                let gpu = if n == 0 { o.target_gpu } else { o.targets[n].gpu };
                assert_eq!(u64::from(f.colors[n].address), gpu, "{list:?}: RT {n}");
            }
            let every = (0..f.n).filter(|&n| f.colors[n].address != 0).fold(0u8, |m, n| m | 1 << n);
            let want = if o.clear_target_mask == 0 { every } else { o.clear_target_mask & every };
            let c = glue71::clear(&d).unwrap();
            assert_eq!(c.draw_buffers & every, want, "{list:?}: clear mask {clear_mask:#x}");
            let st = glue71::draw_state(&d, &f).unwrap();
            for n in 0..f.n {
                if f.colors[n].address != 0 {
                    assert_eq!(st.targets[n].color_mask, o.target_color_mask[n], "{list:?}: RT {n}'s mask");
                }
            }
        }
    }
}

/// The shift moves the clear mask: glClearBufferfv-style masks naming one
/// written target clear only its RT.
#[test]
fn a_clear_of_one_target_clears_its_rt() {
    let mut d = core_draw(&NONE_ATT1_NONE_ATT3);
    d.clear_target_mask = 0b100; /* target 2: attachment 3 */
    assert_eq!(glue71::clear(&d).unwrap().draw_buffers, 0b1000);
    d.clear_target_mask = 0x80; /* only dropped draw buffers */
    assert_eq!(glue71::clear(&d).unwrap().draw_buffers, 0);
}

/// Per-target colour masks move with the targets: target `k`'s mask is RT
/// `s + k`'s, so the written RTs agree and the job's one mask is theirs (in
/// list order instead, RT 3 would take target 3's 0 and the draw would be
/// fill71's "masks differ" refusal).
#[test]
fn per_target_masks_follow_the_shift() {
    let mut d = core_draw(&NONE_ATT1_NONE_ATT3);
    (d.per_target_mask, d.color_mask) = (true, 0x7);
    d.target_color_mask = [0x7, 0, 0x7, 0];
    let f = glue71::frame(&d, glue71::DsPlace::default()).unwrap();
    let st = glue71::draw_state(&d, &f).unwrap();
    assert_eq!((st.targets[1].color_mask, st.targets[3].color_mask), (0x7, 0x7), "targets 0 and 2");
    let (_, job) = fill(&d).unwrap_or_else(|r| panic!("refused: {}: {}", r.module, r.reason));
    let draw = job.draws.iter().find(|v| !v.is_clear).expect("the draw");
    assert_eq!(draw.state.colormask, 0x7, "the written targets' one mask");
}

/// A list past four render targets is malformed: still refused by name.
#[test]
fn a_list_past_four_targets_is_refused() {
    let mut d = core_draw(&NONE_ATT1_NONE_ATT3);
    d.targets[0].out_shift = 2;
    let named = |r: fill71::Refusal| {
        assert_eq!((r.module, r.reason.as_str()), ("glue71", glue71::GLUE71_REFUSALS[5]));
    };
    named(glue71::refusal(&d).unwrap());
    named(glue71::frame(&d, glue71::DsPlace::default()).unwrap_err());
}
