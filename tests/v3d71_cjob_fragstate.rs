// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 C job's fragment-op packets, `CFG_BITS`, `BLEND_ENABLES`,
//! `BLEND_CFG` and `COLOR_WRITE_MASKS`, pinned against Mesa's (cjob71t).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_cjob_fragstate
//! ```
//!
//! tests/v3d71_fragops_pins.rs pins draw71's packets and
//! tests/v3d71_job71_cfgbits.rs the `V3dJob71State` the C job reads; this
//! file closes the gap between them (docs/notes/v3d71-fragops.md section 4):
//! the bytes driver/src/v3d/v3d_job71.c (over v3d_frame.c at
//! `-DV3D_CL_VER=71`) really writes. Each case builds a `draw71::DrawState`
//! from `gl_default`, fills it through fill71 into the `V3dJob71State` of one
//! draw, runs the C builder in a child process (tests/v3d71_backend71_harness.c,
//! as tests/v3d71_job71_fixed.rs does), decodes the binning list with
//! third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml at version 71 and
//! compares the four packets of that draw:
//!
//! * with the field values of Mesa's own 7.1 dumps where one has the state:
//!   tools/v3d/pi5/gl_depthfuncs.clif (GL_EQUAL with the mask on: Z updates
//!   0; GL_LESS with the mask off), gl_blend.clif (colour factors
//!   SRC_ALPHA / ONE_MINUS_SRC_ALPHA, ADD; its alpha factors are ONE / ZERO, ours are
//!   the same pair as the colour ones, so those two fields are draw71's), gl_colormask.clif (`COLOR_WMASKS` 0x66666666 for
//!   glColorMask(R, A)) and the dumps' default draws (ALWAYS, no blend);
//! * with the bytes `draw71::translate` packs for the same state, which
//!   fragops_pins pins to Mesa's by hand (section 2 of the note) and which
//!   also covers GL_LESS with the mask on, for which no dump exists.
//!
//! States: GL defaults; depth GL_LESS and GL_EQUAL, each with writes on and
//! off; blend SRC_ALPHA / ONE_MINUS_SRC_ALPHA; the colour mask R and A only.
//! Only packets that already match Mesa are asserted.
//!
//! NOT asserted (section 3 of the note, gaps between Mesa and yakogl):
//!
//! * G2 mixed-alpha MRT without independent blend (one `BLEND_CFG`, not
//!   Mesa's two);
//! * G3 independent blend and per-target colour masks in the C builder;
//! * G4 `Enable Depth Offset` / `Enable Reverse Facing Primitive` on point
//!   and line draws;
//! * G5 the blend constant colour range;
//! * G6 no gap (Z clip mode, Z clamp, depth bounds, line rasterization,
//!   provoking vertex);
//! * G7 a blend on a target format without TLB blend (not refused yet);
//! * G8 dirty tracking (the C builder emits all four packets on every draw,
//!   Mesa only when dirty): the packets are the state in effect at the draw,
//!   never counted.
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
use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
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

/* ---- where the job's buffers sit (tests/v3d71_backend71_shapes.rs's) ---- */

const G_BCL: u32 = 0x100000;
const G_RCL: u32 = 0x110000;
const G_IND: u32 = 0x120000;
const G_CODE: u32 = 0x200000;
const G_VTX: u32 = 0x300000;
const G_TILE: u32 = 0x400000;
const G_RT0: u32 = 0x1000000;
const G_ZS: u32 = 0x2000000;
const CL_SIZE: u32 = 0x4000;
/// The Pi 5 kernel's page (backend71::PAGE_SIZE); only the allocation sizes
/// the harness reports read it.
const PAGE_SIZE: u32 = 16 * 1024;
const W: u32 = 64;
const H: u32 = 64;

/* ---- our gl_test program's facts (ours_color_uv.h, read as data) ---- */

const OURS_COLOR_UV: &str = include_str!("../tools/v3d/gltest-shaders71/ours_color_uv.h");

/// The header's plain `#define NAME number` lines.
fn defines() -> &'static BTreeMap<String, u64> {
    static D: OnceLock<BTreeMap<String, u64>> = OnceLock::new();
    D.get_or_init(|| {
        let mut m = BTreeMap::new();
        for line in OURS_COLOR_UV.lines() {
            let mut it = line.split_whitespace();
            if it.next() != Some("#define") {
                continue;
            }
            let (Some(name), Some(v)) = (it.next(), it.next()) else { continue };
            if v.starts_with(|c: char| c.is_ascii_digit()) {
                m.insert(name.to_string(), num(v));
            }
        }
        m
    })
}

fn d(name: &str) -> u32 {
    let key = format!("OURS71_COLOR_UV_{name}");
    *defines().get(&key).unwrap_or_else(|| panic!("{key} not in ours_color_uv.h")) as u32
}

fn vattr_sizes(stage: &str) -> [u8; 16] {
    let key = format!("OURS71_COLOR_UV_{stage}_VATTR_SIZES");
    let line = OURS_COLOR_UV.lines().find(|l| l.contains(&key)).unwrap_or_else(|| panic!("{key}"));
    let v: Vec<u8> =
        line[line.find('{').unwrap() + 1..line.find('}').unwrap()].split(',').map(|s| num(s) as u8).collect();
    v.try_into().unwrap()
}

fn fs_prog() -> V3dFsProg {
    V3dFsProg {
        code: G_CODE,
        threads: d("FS_THREADS"),
        single_seg: d("FS_SINGLE_SEG") != 0,
        num_inputs: d("FS_NUM_INPUTS"),
        flat_shade_flags: d("FS_FLAT_SHADE_FLAGS"),
        noperspective_flags: d("FS_NOPERSPECTIVE_FLAGS"),
        centroid_flags: d("FS_CENTROID_FLAGS"),
        flat_shade_flags_hi: 0,
        noperspective_flags_hi: 0,
        centroid_flags_hi: 0,
        writes_z: d("FS_WRITES_Z") != 0,
        disable_ez: d("FS_DISABLE_EZ") != 0,
        uses_center_w: d("FS_USES_CENTER_W") != 0,
        lock_scoreboard_on_first_thrsw: d("FS_LOCK_SCOREBOARD_ON_FIRST_THRSW") != 0,
        uses_implicit_point_line_varyings: d("FS_USES_IMPLICIT_POINT_LINE_VARYINGS") != 0,
        uses_pid: d("FS_USES_PID") != 0,
        uniforms: std::ptr::null(),
        num_uniforms: 0,
    }
}

fn vs_prog(stage: &str, code: u32) -> V3dVsProg {
    let g = |n: &str| d(&format!("{stage}_{n}"));
    V3dVsProg {
        code,
        threads: g("THREADS"),
        single_seg: g("SINGLE_SEG") != 0,
        vpm_input_size: g("VPM_INPUT_SIZE"),
        vpm_output_size: g("VPM_OUTPUT_SIZE"),
        separate_segments: g("SEPARATE_SEGMENTS") != 0,
        vcm_cache_size: g("VCM_CACHE_SIZE"),
        uses_vid: g("USES_VID") != 0,
        uses_iid: g("USES_IID") != 0,
        uses_biid: g("USES_BIID") != 0,
        vattr_sizes: vattr_sizes(stage),
        uniforms: std::ptr::null(),
        num_uniforms: 0,
    }
}

/// gl_test's 40-byte vertex: pos4 +0, colour4 +16, uv2 +32.
const ATTRS: [V3dVertexAttr; 3] = [
    V3dVertexAttr { address: G_VTX, stride: 40, components: 4, divisor: 0 },
    V3dVertexAttr { address: G_VTX + 16, stride: 40, components: 4, divisor: 0 },
    V3dVertexAttr { address: G_VTX + 32, stride: 40, components: 2, divisor: 0 },
];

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

static GATTRS: [attr71::Attr; 3] =
    [float_attr(4, 40, G_VTX), float_attr(4, 40, G_VTX + 16), float_attr(2, 40, G_VTX + 32)];

/// The `V3dJob71State` fill71 hands the C builder for one draw of `st` on the
/// 64x64 window (RGBA8 and D24S8).
fn state_of(mut st: draw71::DrawState) -> V3dJob71State {
    let prog = program();
    let quad_prog = program();
    st.viewport = [0.0, 0.0, W as f32, H as f32];
    let ops = [Op::Draw(Box::new(DrawIn {
        state: st,
        line_width: 1.0,
        blend_color: [0.0; 4],
        program: &prog,
        attrs: &GATTRS,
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
    let fb = Framebuffer { width: W, height: H, tile_alloc: G_TILE, flip_y: false, colors: &colors, ds };
    let quad = ClearQuad { program: &quad_prog, attr: float_attr(3, 36, G_VTX + 0x100), dummy_addr: G_VTX };
    let jobs = fill71::fill(&fb, record71::BCM2712_D0, &History::NEW, &quad, &ops).expect("the draw fills");
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].draws.len(), 1);
    jobs[0].draws[0].state
}

/// What the C job writes for one draw of `st`: its binning list, decoded.
fn c_job(st: &draw71::DrawState) -> Vec<Pk> {
    let draw = Draw { st: state_of(*st), prim: V3D_PRIM_TRIANGLES, count: 6, first: 0 };
    decode_list(&build(&target(true), &clear(true), &[draw]).bcl, "bcl")
}

const HARNESS_C: &str = include_str!("v3d71_backend71_harness.c");

fn find_cc() -> String {
    for c in [std::env::var("CC").unwrap_or_default(), "cc".to_string()] {
        let Some(prog) = c.split_whitespace().next() else { continue };
        if Command::new(prog).arg("--version").output().is_ok() {
            return c;
        }
    }
    panic!("no C compiler ($CC or cc): this test runs driver/src/v3d/v3d_job71.c");
}

fn harness() -> &'static PathBuf {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let cc = find_cc();
        // One directory per process: the gate may run this binary in several
        // rows at once with the same CARGO_TARGET_TMPDIR.
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("v3d71_job71_fixed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("harness");
        let src = dir.join("harness.c");
        std::fs::write(&src, HARNESS_C).unwrap();
        let mesa = format!("{ROOT}/third_party/mesa-26.2.1");
        let mut parts = cc.split_whitespace();
        let out = Command::new(parts.next().unwrap())
            .args(parts)
            .args(["-O1", "-std=c11", "-Wall", "-Wextra", "-Werror", "-D_GNU_SOURCE", "-DHAVE_ENDIAN_H"])
            .arg("-DV3D_CL_VER=71")
            .args(["-isystem", &format!("{mesa}/src"), "-isystem", &format!("{mesa}/include")])
            .args(["-isystem", &format!("{mesa}/src/broadcom")])
            .arg(format!("-I{ROOT}/driver/src/v3d"))
            .arg(format!("-I{ROOT}/driver/src/v3d/generated"))
            .arg(&src)
            .arg(format!("{ROOT}/driver/src/v3d/v3d_job71.c"))
            .arg(format!("{ROOT}/driver/src/v3d/v3d_frame.c"))
            .arg("-o")
            .arg(&exe)
            .arg("-lm")
            .output()
            .expect("run the C compiler");
        assert!(out.status.success(), "harness build failed:\n{}", String::from_utf8_lossy(&out.stderr));
        exe
    })
}

/// The raw bytes of a `#[repr(C)]` plain struct.
fn raw<T>(v: &T) -> Vec<u8> {
    // SAFETY: a plain repr(C) struct read as bytes; padding is never read by C.
    unsafe { std::slice::from_raw_parts((v as *const T).cast::<u8>(), std::mem::size_of::<T>()).to_vec() }
}

fn raw_slice<T>(v: &[T]) -> Vec<u8> {
    // SAFETY: as `raw`, for a slice of plain structs.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)).to_vec() }
}

struct Rd<'a>(&'a [u8]);

impl Rd<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn u32(&mut self) -> u32 {
        u32::from_ne_bytes(self.take(4).try_into().unwrap())
    }
}

/// One draw of a shape: its state, primitive and vertex range.
struct Draw {
    st: V3dJob71State,
    prim: u32,
    count: u32,
    first: u32,
}

/// What the C job wrote: the binning list and the generic tile list.
struct Ours {
    bcl: Vec<u8>,
    tiles: Vec<u8>,
}

/// v3d_job71_begin, v3d_job71_draw for each draw, v3d_job71_end, through the
/// harness's stdin/stdout protocol (its header).
fn build(target: &V3dJob71Target, clear: &V3dJob71Clear, draws: &[Draw]) -> Ours {
    let (fs, vs, cs) = (fs_prog(), vs_prog("VS", G_CODE + 0x100), vs_prog("CS", G_CODE + 0x200));
    let mut inp = vec![];
    let w = |v: &mut Vec<u8>, x: u32| v.extend(x.to_ne_bytes());
    w(&mut inp, 0x3731_4a42);
    w(&mut inp, draws.len() as u32);
    inp.extend(raw(target));
    inp.extend(raw(clear));
    for x in [G_BCL, G_RCL, G_IND, CL_SIZE, PAGE_SIZE] {
        w(&mut inp, x);
    }
    for dr in draws {
        inp.extend(raw(&dr.st));
        inp.extend(raw(&fs));
        inp.extend(raw(&vs));
        inp.extend(raw(&cs));
        for x in [dr.prim, dr.count, dr.first, 0] {
            w(&mut inp, x);
        }
        // no uniform words, no GL uniform storage, three attribute records
        for x in [0, 0, 0, 0, 0, ATTRS.len() as u32] {
            w(&mut inp, x);
        }
        inp.extend(raw_slice(&ATTRS));
    }
    let mut child = Command::new(harness()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&inp).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "harness exit {:?}", out.status.code());
    let mut r = Rd(&out.stdout);
    let (status, at, code) = (r.u32(), r.u32(), r.u32() as i32);
    assert_eq!(status, 0, "the C job refused the shape (status {status}, draw {at}, code {code})");
    r.take(std::mem::size_of::<V3dTiling>());
    let n = r.u32();
    r.take(n as usize * 5 * 4);
    let (ls, le, _qms, _qts) = (r.u32(), r.u32(), r.u32(), r.u32());
    let mut lists: Vec<Vec<u8>> = vec![];
    for _ in 0..3 {
        let used = r.u32() as usize;
        lists.push(r.take(used).to_vec());
    }
    let ind = &lists[2];
    assert!(G_IND <= ls && ls <= le && (le - G_IND) as usize <= ind.len(), "tile list {ls:#x}..{le:#x}");
    Ours { bcl: lists[0].clone(), tiles: ind[(ls - G_IND) as usize..(le - G_IND) as usize].to_vec() }
}

/* ---- the shapes (tools/v3d/pi5/src/gl_shapes.py) ---------------------------- */

const COLOR_RT: V3dJob71Rt = V3dJob71Rt {
    address: G_RT0,
    format: V3D_OUTPUT_IMAGE_FORMAT_RGBA8,
    memory_format: V3D_MEMORY_FORMAT_UIF_NO_XOR,
    height_in_ub_or_stride: 8,
    r_b_swap: false,
    force_alpha_1: false,
    pad: [0; 2],
};

fn target(depth: bool) -> V3dJob71Target {
    let mut t = V3dJob71Target { width: W, height: H, tile_alloc: G_TILE, rts: 1, ..Default::default() };
    t.rt[0] = COLOR_RT;
    if depth {
        t.depth_type = V3D_INTERNAL_TYPE_DEPTH_24;
        t.zs = V3dJob71Zs {
            address: G_ZS,
            format: V3D_OUTPUT_IMAGE_FORMAT_D24S8,
            memory_format: V3D_MEMORY_FORMAT_UIF_NO_XOR,
            height_in_ub: 8,
        };
    }
    t
}

/// glClearColor(0, 0, 0, 1): RGBA8's word 0xff000000.
fn clear(depth: bool) -> V3dJob71Clear {
    let mut c = V3dJob71Clear { z: 1.0, ..Default::default() };
    c.color[0][0] = 0xff00_0000;
    if depth {
        // glClearDepthf(0.5), depth stored (gl_depthfuncs's job stores Z)
        c.z = 0.5;
        c.zs_store = true;
        c.zs_store_aspects = 1; // V3D_JOB71_ZS_DEPTH
        c.zs_cleared = true;
    }
    c
}

/* ---- the packet table of cle/v3d_packet.xml at version 71 ------------------- */

#[derive(Clone, Debug, PartialEq)]
struct Pk {
    name: String,
    fields: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
struct FieldDef {
    name: String,
    start: u32,
    size: u32,
    ty: String,
    minus_one: bool,
    default: Option<u64>,
}

#[derive(Clone, Debug)]
struct PacketDef {
    code: u8,
    name: String,
    fields: Vec<FieldDef>,
    len: usize,
}

fn attr(tag: &str, k: &str) -> Option<String> {
    let pat = format!(" {k}=\"");
    let i = tag.find(&pat)? + pat.len();
    let j = tag[i..].find('"')? + i;
    Some(tag[i..j].to_string())
}

fn ver_ok(tag: &str) -> bool {
    let min = attr(tag, "min_ver").map(|v| v.parse::<u32>().unwrap()).unwrap_or(0);
    let max = attr(tag, "max_ver").map(|v| v.parse::<u32>().unwrap()).unwrap_or(999);
    min <= 71 && 71 <= max
}

/// The CLIF name of a packet (Mesa's clif dump, v3d_decoder.c): its
/// shortname or name, upper case, each run of other characters one `_`.
fn clif_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_uppercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

fn packet_defs() -> &'static [PacketDef] {
    static DEFS: OnceLock<Vec<PacketDef>> = OnceLock::new();
    DEFS.get_or_init(|| {
        let xml = read("third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml");
        let mut defs = vec![];
        let mut cur: Option<PacketDef> = None;
        for raw in xml.lines() {
            let line = raw.trim();
            if line.starts_with("<packet ") {
                if ver_ok(line) {
                    let name = attr(line, "shortname").or_else(|| attr(line, "name")).unwrap();
                    let code = attr(line, "code").unwrap().parse().unwrap();
                    let p = PacketDef { code, name: clif_name(&name), fields: vec![], len: 1 };
                    if line.ends_with("/>") {
                        defs.push(p);
                    } else {
                        cur = Some(p);
                    }
                }
                continue;
            }
            if line.starts_with("</packet>") {
                if let Some(mut p) = cur.take() {
                    let end = p.fields.iter().map(|f| f.start + f.size).max().unwrap_or(0);
                    p.len = 1 + end.div_ceil(8) as usize;
                    defs.push(p);
                }
                continue;
            }
            if let (Some(p), true) = (cur.as_mut(), line.starts_with("<field ")) {
                if !ver_ok(line) {
                    continue;
                }
                let start = attr(line, "start").unwrap();
                let start = match start.strip_suffix('b') {
                    Some(b) => b.parse::<u32>().unwrap() * 8,
                    None => start.parse().unwrap(),
                };
                p.fields.push(FieldDef {
                    name: attr(line, "name").unwrap(),
                    start,
                    size: attr(line, "size").unwrap().parse().unwrap(),
                    ty: attr(line, "type").unwrap(),
                    minus_one: attr(line, "minus_one").as_deref() == Some("true"),
                    default: attr(line, "default").map(|v| v.parse().unwrap()),
                });
            }
        }
        defs
    })
}

fn bits(body: &[u8], start: u32, size: u32) -> u64 {
    let mut v = 0u64;
    for i in 0..size {
        let b = start + i;
        if body[(b / 8) as usize] >> (b % 8) & 1 != 0 {
            v |= 1 << i;
        }
    }
    v
}

/// A field's value as Mesa's CLIF dump prints its first token; an address
/// is `[null]` or `[addr]` (a BO address is not compared).
fn clif_value(f: &FieldDef, raw: u64) -> String {
    let fl = |x: f64| format!("{x:.6}");
    let sext = |v: u64, n: u32| ((v << (64 - n)) as i64) >> (64 - n);
    match f.ty.as_str() {
        "address" if raw == 0 => "[null]".to_string(),
        "address" => "[addr]".to_string(),
        "bool" => format!("{}", raw & 1),
        "float" => fl(f64::from(f32::from_bits(raw as u32))),
        "f187" => fl(f64::from(f32::from_bits((raw as u32) << 16))),
        "s8.8" | "int" => format!("{}", sext(raw, f.size)),
        _ => format!("{}", raw + f.minus_one as u64),
    }
}

fn decode_list(bytes: &[u8], what: &str) -> Vec<Pk> {
    let defs = packet_defs();
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        let code = bytes[i];
        let cands: Vec<&PacketDef> = defs.iter().filter(|d| d.code == code).collect();
        let def = if cands.len() == 1 {
            cands[0]
        } else {
            let body = &bytes[i + 1..];
            *cands
                .iter()
                .find(|d| {
                    d.fields
                        .iter()
                        .filter(|f| f.default.is_some())
                        .all(|f| bits(body, f.start, f.size) == f.default.unwrap())
                })
                .unwrap_or_else(|| panic!("{what}: byte {i}: no 7.1 packet of code {code} matches"))
        };
        assert!(i + def.len <= bytes.len(), "{what}: {} at byte {i} runs past the list", def.name);
        let body = &bytes[i + 1..i + def.len];
        let fields = def.fields.iter().map(|f| (f.name.clone(), clif_value(f, bits(body, f.start, f.size)))).collect();
        out.push(Pk { name: def.name.clone(), fields });
        i += def.len;
    }
    out
}

/* ---- the references ------------------------------------------------------------ */

/// One reference job: its binning list and its other control lists (the
/// generic tile list among them), packets in file order.
struct RefJob {
    bcl: Vec<Pk>,
    tiles: Vec<Pk>,
}

/* ---- the comparison -------------------------------------------------------------- */

/// The state in effect at the (only) draw: the last packet of each name
/// before the draw packet.
fn at_draw(ps: &[Pk]) -> BTreeMap<String, Pk> {
    let draws = ["VERTEX_ARRAY_PRIMS", "INDEXED_PRIM_LIST"];
    let mut m = BTreeMap::new();
    for p in ps {
        if draws.contains(&p.name.as_str()) {
            return m;
        }
        m.insert(p.name.clone(), p.clone());
    }
    panic!("no draw packet in the binning list");
}

/// draw71's packed packet, decoded the same way (the packed bytes are the
/// packet, opcode byte first).
fn packed(bytes: &[u8]) -> Pk {
    let v = decode_list(bytes, "packed");
    assert_eq!(v.len(), 1);
    v.into_iter().next().unwrap()
}

fn field<'a>(p: &'a Pk, name: &str) -> &'a str {
    &p.fields.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("{}: no field {name}: {:?}", p.name, p.fields)).1
}

/// The four packets the C job holds at the draw, against draw71's packing of
/// the same state (the bytes fragops_pins pins to Mesa's).
fn same_as_draw71(st: &draw71::DrawState) -> BTreeMap<String, Pk> {
    let c = at_draw(&c_job(st));
    let p = draw71::translate(st).unwrap();
    assert_eq!(c["CFG_BITS"], packed(&p.cfg.pack()), "CFG_BITS");
    assert_eq!(c["BLEND_ENABLES"], packed(&p.blend_enables.pack()), "BLEND_ENABLES");
    assert_eq!(c["COLOR_WMASKS"], packed(&p.color_write_masks.pack()), "COLOR_WMASKS");
    if p.blend_cfg_count == 1 {
        assert_eq!(c["BLEND_CFG"], packed(&p.blend_cfg[0].unwrap().pack()), "BLEND_CFG");
    }
    c
}

fn base() -> draw71::DrawState {
    draw71::DrawState::gl_default(W, H, false, 1)
}

/// Mesa's dump values: (packet, field, value) as the dump prints them.
fn mesa(c: &BTreeMap<String, Pk>, want: &[(&str, &str, &str)]) {
    for (pk, f, v) in want {
        let p = c.get(*pk).unwrap_or_else(|| panic!("the C job wrote no {pk}"));
        assert_eq!(field(p, f), *v, "{pk}.{f}");
    }
}

#[test]
fn gl_defaults() {
    // the dumps' default draws (gl_colormask, gl_depthfunc): ALWAYS, no Z
    // updates, no stencil, no blend, every colour channel written
    let c = same_as_draw71(&base());
    mesa(
        &c,
        &[
            ("CFG_BITS", "Depth-Test Function", "7"),
            ("CFG_BITS", "Z updates enable", "0"),
            ("CFG_BITS", "Stencil enable", "0"),
            ("CFG_BITS", "Blend enable", "0"),
            ("BLEND_ENABLES", "Mask", "0"),
            ("COLOR_WMASKS", "Mask", "0"),
        ],
    );
    assert!(!c.contains_key("BLEND_CFG"), "no blend: no BLEND_CFG");
}

fn depth(func: draw71::Compare, write: bool) -> BTreeMap<String, Pk> {
    let mut st = base();
    st.depth_test = true;
    st.depth_func = func;
    st.depth_write = write;
    same_as_draw71(&st)
}

#[test]
fn depth_less() {
    // writes on: no dump has it; draw71's bytes (0x0040_9003) are the oracle
    let c = depth(draw71::Compare::Less, true);
    mesa(&c, &[("CFG_BITS", "Depth-Test Function", "1"), ("CFG_BITS", "Z updates enable", "1")]);
    // writes off: gl_depthfuncs's last draw
    let c = depth(draw71::Compare::Less, false);
    mesa(&c, &[("CFG_BITS", "Depth-Test Function", "1"), ("CFG_BITS", "Z updates enable", "0")]);
}

#[test]
fn depth_equal() {
    // gl_depthfuncs's second draw: EQUAL (2) with the mask on, Z updates 0
    // (the state tracker leaves depth_writemask 0 under GL_EQUAL, G1)
    let c = depth(draw71::Compare::Equal, true);
    mesa(&c, &[("CFG_BITS", "Depth-Test Function", "2"), ("CFG_BITS", "Z updates enable", "0")]);
    let c = depth(draw71::Compare::Equal, false);
    mesa(&c, &[("CFG_BITS", "Depth-Test Function", "2"), ("CFG_BITS", "Z updates enable", "0")]);
}

#[test]
fn blend_src_alpha_one_minus_src_alpha() {
    use draw71::{BlendEq, BlendFactor, BlendMode};
    let mut st = base();
    st.targets[0].blend_enable = true;
    st.targets[0].blend = BlendEq {
        rgb_mode: BlendMode::Add,
        rgb_src: BlendFactor::SrcAlpha,
        rgb_dst: BlendFactor::InvSrcAlpha,
        alpha_mode: BlendMode::Add,
        alpha_src: BlendFactor::SrcAlpha,
        alpha_dst: BlendFactor::InvSrcAlpha,
    };
    let c = same_as_draw71(&st);
    // gl_blend's first draw is glBlendFuncSeparate(SRC_ALPHA,
    // ONE_MINUS_SRC_ALPHA, ONE, ZERO): the colour half and the rest of the
    // packets are the same; the alpha factors here are SRC_ALPHA /
    // ONE_MINUS_SRC_ALPHA (6 / 7), so those two fields are not Mesa's dump.
    mesa(
        &c,
        &[
            ("CFG_BITS", "Blend enable", "1"),
            ("CFG_BITS", "Depth-Test Function", "7"),
            ("CFG_BITS", "Z updates enable", "0"),
            ("BLEND_ENABLES", "Mask", "255"),
            ("BLEND_CFG", "Color blend mode", "0"),
            ("BLEND_CFG", "Color blend src factor", "6"),
            ("BLEND_CFG", "Color blend dst factor", "7"),
            ("BLEND_CFG", "Alpha blend mode", "0"),
            ("BLEND_CFG", "Alpha blend src factor", "6"),
            ("BLEND_CFG", "Alpha blend dst factor", "7"),
            ("BLEND_CFG", "Render Target Mask", "255"),
            ("COLOR_WMASKS", "Mask", "0"),
        ],
    );
}

#[test]
fn color_mask_red_alpha() {
    // glColorMask(R, A): gl_colormask's first draw, COLOR_WMASKS
    // 1717986918 = 0x66666666 (a set nibble bit disables: G and B)
    let mut st = base();
    st.targets[0].color_mask = 0b1001;
    let c = same_as_draw71(&st);
    mesa(
        &c,
        &[
            ("COLOR_WMASKS", "Mask", "1717986918"),
            ("BLEND_ENABLES", "Mask", "0"),
            ("CFG_BITS", "Blend enable", "0"),
            ("CFG_BITS", "Depth-Test Function", "7"),
        ],
    );
}
