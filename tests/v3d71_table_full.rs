// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 table's fixed capacities (docs/notes/v3d71-nostd.md item N7):
//! `yakogl_backend_v3d71` (src/v3d/table71.rs) records into a queue of
//! `QUEUE_CAP` slots and copies the draws' uniforms into fixed pools, with
//! no allocator. A frame of more draws than the queue holds is submitted
//! when the queue is full; a platform budget above the queue is clamped to
//! it; a draw whose uniforms do not fit beside the queue submits the queue
//! first; and one whose uniforms do not fit the empty pools is refused by
//! name (`REF_POOLS`), leaving the table as it was.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_table_full
//! ```
//!
//! The OSAL and the C builder are tests/v3d71_table_rig/mod.rs's; the draw
//! is tests/v3d71_table_draw.rs's (gl_test's `color_uv` program,
//! tools/v3d/gltest-shaders71/ours_color_uv.h, on a 64x64 RGBA8 window with
//! a D24S8). A job's draws are counted from its binning list's length:
//! every draw of these writes the same packets (v3d_job71 writes every state
//! packet for every draw), so a list is a fixed part plus the same bytes a
//! draw.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(feature = "gpu-v3d71")]

mod v3d71_table_rig;

use std::collections::BTreeMap;
use std::ffi::c_void;

use v3d71_table_rig::{gpu_block, kicks, log_lines, logs_with, osal_counts, rig};
use yakogl::backend::{
    self, GlesAttrib, GlesDraw, GlesDrawTarget, GLES_ATTRIBF_FLOAT32, GLES_CULL_NONE, GLES_PRIM_TRIANGLES,
    GLES_SOP_KEEP, GLES_SURF_RGBA8888,
};
use yakogl::shaderc::{ShcShader, ShcV3dUniform, ShcV3dVs};
use yakogl::util::ENOMEM;
use yakogl::v3d::table71::{self, QUEUE_CAP, REFUSAL_PREFIX, REF_POOLS, WORD_POOL};

/* ---- the program (tests/v3d71_table_draw.rs's color_uv) ------------------------------ */

const OURS_COLOR_UV: &str = include_str!("../tools/v3d/gltest-shaders71/ours_color_uv.h");

fn num(s: &str) -> u64 {
    let s = s.trim().trim_end_matches(['u', 'U', 'l', 'L']);
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).unwrap_or_else(|e| panic!("{s}: {e}")),
        None => s.parse().unwrap_or_else(|e| panic!("{s}: {e}")),
    }
}

/// A program header as numbers: `#define`s, `{ ... }` defines and arrays.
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

/// gl_test's `color_uv` as the online compiler links it for 7.1: the
/// fragment program at 0, the vertex program at 0x100, the coordinate
/// program at 0x200.
fn color_uv() -> &'static ShcShader {
    static P: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let p = *P.get_or_init(|| {
        let h = c_header(OURS_COLOR_UV);
        let up = "OURS71_COLOR_UV";
        let list = |s: &str| -> (*const ShcV3dUniform, u32) {
            let n = h.d(&format!("{up}_{}_NUM_UNIFORMS", s.to_ascii_uppercase()));
            let words: Vec<ShcV3dUniform> = match h.lists.get(&format!("ours71_color_uv_{s}_uniforms")) {
                Some(v) => v.chunks(2).map(|c| ShcV3dUniform { contents: c[0] as u32, data: c[1] as u32 }).collect(),
                None => vec![],
            };
            assert_eq!(words.len(), n as usize, "{s}: the uniform list");
            (Box::leak(words.into_boxed_slice()).as_ptr(), n)
        };
        let vs = |s: &str, off: u32| -> ShcV3dVs {
            let v = &h.lists[&format!("{up}_{s}_VATTR_SIZES")];
            let (uniforms, num_uniforms) = list(&s.to_ascii_lowercase());
            ShcV3dVs {
                code_off: off,
                code_bytes: h.d(&format!("{up}_{s}_NUM_WORDS")) * 8,
                uniforms,
                num_uniforms,
                vpm_input_size: h.d(&format!("{up}_{s}_VPM_INPUT_SIZE")),
                vpm_output_size: h.d(&format!("{up}_{s}_VPM_OUTPUT_SIZE")),
                vcm_cache_size: h.d(&format!("{up}_{s}_VCM_CACHE_SIZE")),
                threads: h.d(&format!("{up}_{s}_THREADS")) as u8,
                single_seg: h.b(&format!("{up}_{s}_SINGLE_SEG")) as u8,
                separate_segments: h.b(&format!("{up}_{s}_SEPARATE_SEGMENTS")) as u8,
                uses_vid: h.b(&format!("{up}_{s}_USES_VID")) as u8,
                uses_iid: h.b(&format!("{up}_{s}_USES_IID")) as u8,
                uses_biid: h.b(&format!("{up}_{s}_USES_BIID")) as u8,
                writes_psiz: h.b(&format!("{up}_{s}_WRITES_PSIZ")) as u8,
                vattr_sizes: core::array::from_fn(|i| v[i] as u8),
            }
        };
        let mut sh = ShcShader::ZERO;
        sh.usc_dw = 0x300 / 4;
        sh.uses_discard = h.b(&format!("{up}_FS_USES_DISCARD")) as u8;
        let v = &mut sh.v3d;
        v.linked = 1;
        v.num_records = h.d(&format!("{up}_NUM_ATTRS")) as u8;
        for (loc, name) in ["A_POS", "A_COLOR", "A_UV"].iter().enumerate() {
            v.record_of_location[loc] = h.d(&format!("{up}_ATTR_{name}_RECORD")) as u8;
        }
        let (uniforms, num_uniforms) = list("fs");
        let f = &mut v.fs;
        (f.code_off, f.code_bytes) = (0, h.d(&format!("{up}_FS_NUM_WORDS")) * 8);
        (f.uniforms, f.num_uniforms) = (uniforms, num_uniforms);
        f.num_inputs = h.d(&format!("{up}_FS_NUM_INPUTS"));
        f.flat_shade_flags = h.d(&format!("{up}_FS_FLAT_SHADE_FLAGS"));
        f.noperspective_flags = h.d(&format!("{up}_FS_NOPERSPECTIVE_FLAGS"));
        f.centroid_flags = h.d(&format!("{up}_FS_CENTROID_FLAGS"));
        f.threads = h.d(&format!("{up}_FS_THREADS")) as u8;
        f.single_seg = h.b(&format!("{up}_FS_SINGLE_SEG")) as u8;
        f.writes_z = h.b(&format!("{up}_FS_WRITES_Z")) as u8;
        f.disable_ez = h.b(&format!("{up}_FS_DISABLE_EZ")) as u8;
        f.uses_center_w = h.b(&format!("{up}_FS_USES_CENTER_W")) as u8;
        f.lock_scoreboard_on_first_thrsw = h.b(&format!("{up}_FS_LOCK_SCOREBOARD_ON_FIRST_THRSW")) as u8;
        f.uses_implicit_point_line_varyings = h.b(&format!("{up}_FS_USES_IMPLICIT_POINT_LINE_VARYINGS")) as u8;
        f.uses_pid = h.b(&format!("{up}_FS_USES_PID")) as u8;
        f.rt_mask = 1;
        v.vs = vs("VS", 0x100);
        v.cs = vs("CS", 0x200);
        Box::leak(Box::new(sh)) as *const ShcShader as usize
    });
    // SAFETY: leaked above, never freed or written again.
    unsafe { &*(p as *const ShcShader) }
}

/* ---- the GL core's side ---------------------------------------------------------- */

const STRIDE: u32 = 40;
const VERTICES: usize = 6;
const G_SIZE: u32 = 64;
const DS_ID: u32 = 200;

/// A 64x64 RGBA8 window with a D24S8, its surface and the program's code in
/// GPU memory, the vertices as a buffer object, and the GL uniform blocks a
/// draw can point at.
struct Core {
    surface: u32,
    code: u32,
    vbo: u32,
    /// A uniform block of [`WORD_POOL`] words (each draw names a prefix).
    block: Vec<u32>,
}

impl Core {
    fn new() -> Core {
        let vbo = gpu_block(VERTICES * STRIDE as usize);
        let bytes: Vec<u8> = (0..VERTICES * STRIDE as usize).map(|i| (i * 7 + 3) as u8).collect();
        v3d71_table_rig::gpu_write(vbo, &bytes);
        Core {
            surface: gpu_block((G_SIZE * G_SIZE * 4) as usize),
            code: gpu_block(0x300),
            vbo,
            block: (0..WORD_POOL as u32).map(|i| 0x3f80_0000 | (i & 0xff)).collect(),
        }
    }

    /// `glDrawArrays(GL_TRIANGLES, 0, 6)` with `color_uv`, every array from
    /// the buffer object, no GL uniform block.
    fn draw(&self) -> GlesDraw {
        let mut d = GlesDraw::ZERO;
        d.target_gpu = u64::from(self.surface);
        (d.target_w, d.target_h) = (G_SIZE, G_SIZE);
        d.target_format = GLES_SURF_RGBA8888;
        d.target_alpha_bits = 8;
        d.targets[0] = GlesDrawTarget { gpu: u64::from(self.surface), w: G_SIZE, h: G_SIZE, format: 0, out_shift: 0 };
        d.num_targets = 1;
        d.samples = 1;
        d.viewport = [0, 0, G_SIZE as i32, G_SIZE as i32];
        d.depth_range = [0.0, 1.0];
        d.ds_persist = true;
        (d.ds_id, d.depth_id, d.stencil_id) = (DS_ID, DS_ID, DS_ID);
        (d.ds_w, d.ds_h) = (G_SIZE, G_SIZE);
        d.prim = GLES_PRIM_TRIANGLES;
        (d.color_write, d.color_mask) = (true, 0xf);
        (d.stencil_write_mask, d.stencil_back_write_mask) = (0xff, 0xff);
        d.sample_mask = 0xf;
        d.index_count = VERTICES as u32;
        d.instance_count = 1;
        d.line_width = 1.0;
        d.fs = color_uv();
        d.fs_usc_gpu = u64::from(self.code);
        for (k, (comps, off)) in [(4u8, 0u32), (4, 16), (2, 32)].into_iter().enumerate() {
            d.attribs[k] = GlesAttrib {
                vi_reg: k as u8,
                components: comps,
                format: GLES_ATTRIBF_FLOAT32,
                stride: STRIDE,
                offset: off,
                buffer_gpu: u64::from(self.vbo),
                ..GlesAttrib::ZERO
            };
        }
        d.num_attribs = 3;
        (d.depth_func, d.depth_write) = (backend::GLES_CMP_LESS, true);
        (d.stencil_func, d.stencil_cmp_mask) = (backend::GLES_CMP_ALWAYS, 0xff);
        (d.stencil_back_func, d.stencil_back_cmp_mask) = (backend::GLES_CMP_ALWAYS, 0xff);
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
        d
    }

    /// [`Core::draw`] with GL uniform blocks of `vs` and `fs` words.
    fn draw_with_blocks(&self, vs: u16, fs: u16) -> GlesDraw {
        let mut d = self.draw();
        (d.vs_uniform_cpu, d.vs_uniform_dwords) = (self.block.as_ptr() as *const c_void, vs);
        (d.fs_uniform_cpu, d.fs_uniform_dwords) = (self.block.as_ptr() as *const c_void, fs);
        d
    }
}

/// The binning list's length of each job submitted.
fn bcl_lengths() -> Vec<usize> {
    kicks().iter().map(|k| k.bcl().len()).collect()
}

/// The draws of each job, from the binning lists' lengths and the length of
/// a job of one draw (`one`): every draw here writes the same bytes.
fn draws_of(lengths: &[usize], one: usize, per: usize) -> Vec<usize> {
    lengths
        .iter()
        .map(|&l| {
            assert_eq!((l - one) % per, 0, "a job's list is a fixed part and the same bytes a draw: {l}");
            (l - one) / per + 1
        })
        .collect()
}

/// The bytes one draw adds to a binning list: two jobs of one and of two
/// draws on a fresh table.
fn draw_bytes(c: &Core) -> (usize, usize) {
    for n in [1, 2] {
        for _ in 0..n {
            assert_eq!(backend::draw(&c.draw()), 0, "{:?}", log_lines());
        }
        assert_eq!(backend::finish(), 0);
    }
    let l = bcl_lengths();
    let n = l.len();
    (l[n - 2], l[n - 1] - l[n - 2])
}

/* ---- the queue ------------------------------------------------------------------------- */

/// 300 draws in one frame: the first 256 are one job, submitted when the
/// 257th comes; the other 44 are the next.
#[test]
fn three_hundred_draws_flush_at_the_queues_capacity() {
    let g = rig();
    assert_eq!(QUEUE_CAP, 256);
    assert_eq!(backend::init(), 0, "{:?}", log_lines());
    let c = Core::new();
    let (one, per) = draw_bytes(&c);
    let before = osal_counts().0;
    for n in 1..=300 {
        assert_eq!(backend::draw(&c.draw()), 0, "draw {n}: {:?}", log_lines());
        let submitted = osal_counts().0 - before;
        assert_eq!(submitted, usize::from(n > QUEUE_CAP), "after draw {n}");
    }
    assert_eq!(backend::finish(), 0);
    assert_eq!(osal_counts().0 - before, 2);
    let lengths = bcl_lengths();
    assert_eq!(draws_of(&lengths[lengths.len() - 2..], one, per), [256, 44]);
    assert_eq!(table71::refused_draws(), 0);
    assert!(logs_with(REFUSAL_PREFIX).is_empty(), "{:?}", logs_with(REFUSAL_PREFIX));
    drop(g);
}

/// A platform budget above the queue's capacity is clamped to it, and the
/// log says so; the arenas are sized for the clamped budget and the queue is
/// submitted at 256 draws.
#[test]
fn a_larger_budget_is_clamped_to_the_queue() {
    let g = rig();
    v3d71_table_rig::set_draws_per_job(1024);
    assert_eq!(backend::init(), 0, "{:?}", log_lines());
    assert_eq!(
        logs_with("the platform's budget of 1024 draws a job is clamped to the queue's 256").len(),
        1,
        "{:?}",
        log_lines()
    );
    assert_eq!(logs_with("job arenas for 256 draws (the platform's budget)").len(), 1, "{:?}", log_lines());
    let sizes: Vec<usize> = v3d71_table_rig::live_allocs().iter().map(|a| a.1).collect();
    assert_eq!(sizes[0], (table71::BCL_FIXED + 256 * table71::BCL_BYTES_PER_DRAW) as usize);
    let c = Core::new();
    for n in 1..=257 {
        assert_eq!(backend::draw(&c.draw()), 0, "draw {n}: {:?}", log_lines());
    }
    assert_eq!(osal_counts().0, 1, "the 257th draw submitted the queue");
    assert_eq!(backend::finish(), 0);
    assert_eq!(osal_counts().0, 2);
    drop(g);
}

/* ---- the pools ------------------------------------------------------------------------- */

/// Draws whose GL uniform blocks fill the word pool: the one that does not
/// fit beside the queue submits the queue first and is queued itself.
#[test]
fn a_draw_past_the_word_pool_submits_the_queue_first() {
    let g = rig();
    assert_eq!(backend::init(), 0, "{:?}", log_lines());
    let c = Core::new();
    let (one, per) = draw_bytes(&c);
    let before = osal_counts().0;
    /* 16 draws of 4096 words fill the 64 Ki-word pool exactly */
    let words = 4096u16;
    let fit = WORD_POOL / words as usize;
    assert_eq!(fit, 16);
    for n in 1..=fit {
        assert_eq!(backend::draw(&c.draw_with_blocks(0, words)), 0, "draw {n}: {:?}", log_lines());
    }
    assert_eq!(osal_counts().0, before, "the pool holds {fit} blocks");
    assert_eq!(backend::draw(&c.draw_with_blocks(0, words)), 0, "{:?}", log_lines());
    assert_eq!(osal_counts().0 - before, 1, "the draw past the pool submitted the queue");
    assert_eq!(backend::finish(), 0);
    let lengths = bcl_lengths();
    assert_eq!(draws_of(&lengths[lengths.len() - 2..], one, per), [fit, 1]);
    assert_eq!(table71::refused_draws(), 0);
    drop(g);
}

/// A draw whose uniform blocks do not fit the empty pools is refused by
/// name, once the draws before it were submitted; the table records the
/// next draw as if it had not come.
#[test]
fn an_oversized_uniform_block_is_refused_by_name() {
    let g = rig();
    assert_eq!(backend::init(), 0, "{:?}", log_lines());
    let c = Core::new();
    for _ in 0..3 {
        assert_eq!(backend::draw(&c.draw_with_blocks(16, 16)), 0, "{:?}", log_lines());
    }
    assert_eq!(osal_counts().0, 0);
    /* 2 x 65535 words: more than the word pool holds */
    assert!(2 * u16::MAX as usize > WORD_POOL);
    let big = c.draw_with_blocks(u16::MAX, u16::MAX);
    assert_eq!(backend::draw(&big), -ENOMEM, "{:?}", log_lines());
    assert_eq!(osal_counts().0, 1, "the queue went first");
    assert_eq!(table71::refused_draws(), 1);
    let line = format!("{REFUSAL_PREFIX}{REF_POOLS}");
    assert_eq!(logs_with(&line).len(), 1, "{:?}", log_lines());
    /* refused again: counted, logged once */
    assert_eq!(backend::draw(&big), -ENOMEM);
    assert_eq!(table71::refused_draws(), 2);
    assert_eq!(logs_with(&line).len(), 1, "{:?}", log_lines());
    /* the pools are as they were: the next draws are recorded */
    for _ in 0..2 {
        assert_eq!(backend::draw(&c.draw_with_blocks(16, 16)), 0, "{:?}", log_lines());
    }
    assert_eq!(backend::finish(), 0);
    assert_eq!(osal_counts().0, 2);
    drop(g);
}
