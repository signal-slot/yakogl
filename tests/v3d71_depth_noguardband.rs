// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A depth range whose |Z scale| is under 0.01 on V3D 7.1: the Z clipper
//! packet of the Rust table (`src/v3d/draw71.rs`), of the C job
//! (`driver/src/v3d/v3d_job71.c`) and of Mesa 26.2.1, compared as bytes.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_depth_noguardband
//! ```
//!
//! Mesa's 7.1 `v3dX(emit_state)` (`src/gallium/drivers/v3d/v3dx_emit.c`
//! 464-488) writes `Clipper Z Scale and Offset no guardband` (opcode 112,
//! `cle/v3d_packet.xml` 934, min_ver 71) instead of `Clipper Z Scale and
//! Offset` (111) when `fabsf(viewport.scale[2]) < 0.01f`, with the same Z
//! scale and offset; `Clipper Z min/max clipping planes` follows from
//! `util_viewport_zmin_zmax` either way (v3dx_emit.c:489-493,
//! `util/u_viewport.h` 38-52, `clip_halfz` false for GL's -1..1 clip Z).
//! glDepthRangef's values are saturated (`main/viewport.c` 292-293) and
//! made scale and translate in double (`_mesa_get_viewport_xform`,
//! `main/viewport.c` 554-556). That code is written out below and packed
//! with the XML ([`encode`]); it is Mesa's reference.
//!
//! For depth ranges on both sides of 0.01 (`glDepthRangef(0.5, 0.5)`,
//! `(0, 0)`, `(1, 1)` as dEQP-GLES2.functional.depth_range's
//! `half_to_half`, `zero_to_zero`, `one_to_one`, and a normal `(0, 1)`):
//!
//! * `draw71::translate`'s packet bytes (`StatePackets71::clipper_z_packet`,
//!   `clipper_z_min_max`) are Mesa's;
//! * the C job's binning list, built through fill71 in a child process
//!   (tests/v3d71_backend71_harness.c, the method and harness of
//!   tests/v3d71_cjob_fragstate_gaps.rs, copied here), holds exactly one Z
//!   clipper packet per draw, and its bytes and the `CLIPZ` bytes are Mesa's;
//! * a depth range that is not finite is refused by the Rust table
//!   (`Refusal71::ViewportNotFinite`, through fill71 as well), and a Z scale
//!   that is not finite is refused by the C job.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![allow(dead_code)]

/// The GL core's back-end types: glue71 reads `crate::backend`.
mod backend {
    pub use yakogl::backend::*;
}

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
        let dir =
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("v3d71_depth_noguardband-{}", std::process::id()));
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

/* ---- the packet table of cle/v3d_packet.xml at version 71 ------------------- */

#[derive(Clone, Debug, PartialEq)]
struct Pk {
    name: String,
    fields: Vec<(String, String)>,
    /// the packet's bytes, opcode first (empty for a dump's packet)
    raw: Vec<u8>,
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
        out.push(Pk { name: def.name.clone(), fields, raw: bytes[i..i + def.len].to_vec() });
        i += def.len;
    }
    out
}

/* ---- the job: fill71, then the C builder ---------------------------------------- */

/// One draw of a job: its GL state, mode, vertex count and blend colour.
#[derive(Clone, Copy)]
struct Spec {
    st: draw71::DrawState,
    mode: u32,
    count: u32,
    blend_color: [f32; 4],
}

impl Spec {
    fn tri(st: draw71::DrawState) -> Spec {
        Spec { st, mode: GL_TRIANGLES, count: 6, blend_color: [0.0; 4] }
    }
}

/// Where colour target `i` sits (G_RT0 and up, clear of G_ZS for 8 targets).
fn g_rt(i: usize) -> u32 {
    G_RT0 + i as u32 * 0x10_0000
}

/// What fill71 hands the C builder for one job.
struct Filled {
    target: V3dJob71Target,
    clear: V3dJob71Clear,
    states: Vec<V3dJob71State>,
}

/// The draws of `specs` on a 64x64 framebuffer object (not flipped) whose
/// colour targets have the GL sized `formats`, with a D24S8 image when `ds`,
/// through fill71 into one job; fill71's refusal as text.
fn fill_job(formats: &[u32], ds: bool, specs: &[Spec]) -> Result<Filled, String> {
    let prog = program();
    let quad_prog = program();
    let ops: Vec<Op> = specs
        .iter()
        .map(|s| {
            let mut st = s.st;
            st.viewport = [0.0, 0.0, W as f32, H as f32];
            Op::Draw(Box::new(DrawIn {
                state: st,
                line_width: 1.0,
                blend_color: s.blend_color,
                program: &prog,
                attrs: &GATTRS,
                dummy_addr: G_VTX,
                prim: prim71::Draw::arrays(s.mode, 0, u64::from(s.count)),
                vs_words: &[],
                fs_words: &[],
                oq_addr: 0,
            }))
        })
        .collect();
    let colors: Vec<ColorBuffer> = formats
        .iter()
        .enumerate()
        .map(|(i, &f)| ColorBuffer {
            gl_format: f,
            address: g_rt(i),
            memory_format: V3D_MEMORY_FORMAT_UIF_NO_XOR,
            height_in_ub_or_stride: 8,
        })
        .collect();
    let ds = ds.then_some(DsBuffer {
        gl_format: fill71::GL_DEPTH24_STENCIL8,
        address: G_ZS,
        memory_format: V3D_MEMORY_FORMAT_UIF_NO_XOR,
        height_in_ub: 8,
        stencil_address: 0,
    });
    let fb = Framebuffer { width: W, height: H, tile_alloc: G_TILE, flip_y: false, colors: &colors, ds };
    let quad = ClearQuad { program: &quad_prog, attr: float_attr(3, 36, G_VTX + 0x100), dummy_addr: G_VTX };
    let jobs = fill71::fill(&fb, record71::BCM2712_D0, &History::NEW, &quad, &ops).map_err(|e| e.to_string())?;
    assert_eq!(jobs.len(), 1, "one job");
    assert_eq!(jobs[0].draws.len(), specs.len(), "every draw filled");
    Ok(Filled { target: jobs[0].target, clear: jobs[0].clear, states: jobs[0].draws.iter().map(|d| d.state).collect() })
}

fn v3d_prim(mode: u32) -> u32 {
    match mode {
        prim71::GL_POINTS => V3D_PRIM_POINTS,
        prim71::GL_LINES => V3D_PRIM_LINES,
        prim71::GL_TRIANGLES => V3D_PRIM_TRIANGLES,
        m => panic!("mode {m}"),
    }
}

/// One draw for the harness: its state, primitive and vertex range.
struct Draw {
    st: V3dJob71State,
    prim: u32,
    count: u32,
    first: u32,
}

/// What the C job wrote: the binning list and the render list.
struct Ours {
    bcl: Vec<u8>,
    rcl: Vec<u8>,
}

/// v3d_job71_begin, v3d_job71_draw for each draw, v3d_job71_end, through the
/// harness's stdin/stdout protocol (its header).
fn build(target: &V3dJob71Target, clear: &V3dJob71Clear, draws: &[Draw]) -> Ours {
    try_build(target, clear, draws).unwrap_or_else(|(status, at, code)| {
        panic!("the C job refused the shape (status {status}, draw {at}, code {code})")
    })
}

/// As [`build`]; the C job's refusal is `Err((status, draw, code))`.
fn try_build(target: &V3dJob71Target, clear: &V3dJob71Clear, draws: &[Draw]) -> Result<Ours, (u32, u32, i32)> {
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
    if status != 0 {
        return Err((status, at, code));
    }
    r.take(std::mem::size_of::<V3dTiling>());
    let n = r.u32();
    r.take(n as usize * 5 * 4);
    let _ = (r.u32(), r.u32(), r.u32(), r.u32());
    let mut lists: Vec<Vec<u8>> = vec![];
    for _ in 0..3 {
        let used = r.u32() as usize;
        lists.push(r.take(used).to_vec());
    }
    Ok(Ours { bcl: lists[0].clone(), rcl: lists[1].clone() })
}

/// The C job's lists, cut into packets.
struct Job {
    bcl: Vec<Pk>,
    rcl: Vec<Pk>,
}

fn c_job(formats: &[u32], ds: bool, specs: &[Spec]) -> Job {
    let f = fill_job(formats, ds, specs).unwrap_or_else(|e| panic!("{formats:#x?}: fill71 refused: {e}"));
    let mut first = 0;
    let draws: Vec<Draw> = f
        .states
        .iter()
        .zip(specs)
        .map(|(st, s)| {
            let d = Draw { st: *st, prim: v3d_prim(s.mode), count: s.count, first };
            first += s.count;
            d
        })
        .collect();
    let o = build(&f.target, &f.clear, &draws);
    Job { bcl: decode_list(&o.bcl, "bcl"), rcl: decode_list(&o.rcl, "rcl") }
}

/* ---- packing with the XML (Mesa's side) ----------------------------------------- */

fn def_of(name: &str) -> &'static PacketDef {
    let v: Vec<&PacketDef> = packet_defs().iter().filter(|d| d.name == name).collect();
    assert_eq!(v.len(), 1, "{name}: one 7.1 packet");
    v[0]
}

fn set_bits(body: &mut [u8], start: u32, size: u32, v: u64) {
    assert!(size >= 64 || v >> size == 0, "{v:#x} does not fit {size} bits");
    for i in 0..size {
        if v >> i & 1 != 0 {
            let b = start + i;
            body[(b / 8) as usize] |= 1 << (b % 8);
        }
    }
}

/// The bytes of the 7.1 packet `name` (its CLIF name) with the field values
/// `vals` as the XML's pack code (gen_pack_header.py) lays them out; every
/// field must be given.
fn encode(name: &str, vals: &[(&str, u64)]) -> Vec<u8> {
    let def = def_of(name);
    for (k, _) in vals {
        assert!(def.fields.iter().any(|f| f.name == *k), "{name} has no field {k}");
    }
    let mut out = vec![0u8; def.len];
    out[0] = def.code;
    for f in &def.fields {
        let v = match (vals.iter().find(|v| v.0 == f.name), f.default) {
            (Some(&(_, v)), _) => v - u64::from(f.minus_one),
            (None, Some(d)) => d,
            (None, None) => panic!("{name}: field {} not given", f.name),
        };
        set_bits(&mut out[1..], f.start, f.size, v);
    }
    out
}

/* ---- Mesa 26.2.1's viewport Z, written out ------------------------------------ */

/// glDepthRangef(n, f) as Mesa makes it the gallium viewport's Z: `SATURATE`
/// (main/viewport.c:292-293), then `_mesa_get_viewport_xform` for
/// GL_NEGATIVE_ONE_TO_ONE (main/viewport.c:554-556), in double, stored as
/// float. (scale, translate).
fn mesa_viewport_z(n: f32, f: f32) -> (f32, f32) {
    let (n, f) = (f64::from(n.clamp(0.0, 1.0)), f64::from(f.clamp(0.0, 1.0)));
    ((0.5 * (f - n)) as f32, (0.5 * (n + f)) as f32)
}

/// Mesa's Z clipper packet (v3dx_emit.c:464-488): the no-guardband one when
/// `fabsf(scale) < 0.01f`.
fn mesa_clipper_z(scale: f32, translate: f32) -> Vec<u8> {
    let name = if scale.abs() < 0.01f32 { "CLIPPER_Z_NO_GUARDBAND" } else { "CLIPPER_Z" };
    encode(
        name,
        &[
            ("Viewport Z Offset (Zc to Zs)", u64::from(translate.to_bits())),
            ("Viewport Z Scale (Zc to Zs)", u64::from(scale.to_bits())),
        ],
    )
}

/// Mesa's `CLIPPER_Z_MIN_MAX_CLIPPING_PLANES` (v3dx_emit.c:489-493,
/// util_viewport_zmin_zmax with halfz false).
fn mesa_clipz(scale: f32, translate: f32) -> Vec<u8> {
    let (a, b) = (translate - scale, translate + scale);
    let (min, max) = if a < b { (a, b) } else { (b, a) };
    encode("CLIPZ", &[("Minimum Zw", u64::from(min.to_bits())), ("Maximum Zw", u64::from(max.to_bits()))])
}

/* ---- the draws ------------------------------------------------------------------ */

const Z_PACKETS: [&str; 2] = ["CLIPPER_Z", "CLIPPER_Z_NO_GUARDBAND"];

/// glDepthRangef(n, f): no-guardband ranges (|Z scale| under 0.01: dEQP's
/// half_to_half, zero_to_zero, one_to_one, near ones and a reversed one),
/// then guardband ones (the default, a reversed one, and 0..0.02, whose Z
/// scale is 0.01 itself: Mesa's test is `<`).
const SMALL: [[f32; 2]; 6] = [[0.5, 0.5], [0.0, 0.0], [1.0, 1.0], [0.5, 0.505], [0.31, 0.3], [0.995, 1.0]];
const NORMAL: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 0.0], [0.25, 0.75], [0.0, 0.02]];

fn depth_state(range: [f32; 2]) -> draw71::DrawState {
    let mut st = draw71::DrawState::gl_default(W, H, false, 1);
    st.depth_range = range;
    st.depth_test = true;
    st.depth_write = true;
    st.depth_func = draw71::Compare::Less;
    st
}

/// The packets of a list from START_TILE_BINNING on.
fn binning(ps: &[Pk]) -> &[Pk] {
    let start = ps.iter().position(|p| p.name == "START_TILE_BINNING").expect("START_TILE_BINNING") + 1;
    &ps[start..]
}

/// The bytes of every packet named in `names`, in list order.
fn bytes_of(ps: &[Pk], names: &[&str]) -> Vec<Vec<u8>> {
    ps.iter().filter(|p| names.contains(&p.name.as_str())).map(|p| p.raw.clone()).collect()
}

const RGBA8: u32 = fill71::GL_RGBA8;

#[test]
fn mesa_reference_takes_the_no_guardband_packet_under_0_01() {
    for r in SMALL {
        let (s, t) = mesa_viewport_z(r[0], r[1]);
        assert!(s.abs() < 0.01, "{r:?}");
        assert_eq!(mesa_clipper_z(s, t)[0], 112, "{r:?}");
    }
    for r in NORMAL {
        let (s, t) = mesa_viewport_z(r[0], r[1]);
        assert!(s.abs() >= 0.01, "{r:?}");
        assert_eq!(mesa_clipper_z(s, t)[0], 111, "{r:?}");
    }
    // the XML's two packets have the same layout: only the opcode differs
    let (s, t) = mesa_viewport_z(0.5, 0.5);
    let ng = mesa_clipper_z(s, t);
    let g = encode(
        "CLIPPER_Z",
        &[
            ("Viewport Z Offset (Zc to Zs)", u64::from(t.to_bits())),
            ("Viewport Z Scale (Zc to Zs)", u64::from(s.to_bits())),
        ],
    );
    assert_eq!((ng.len(), g.len()), (9, 9));
    assert_eq!(ng[1..], g[1..]);
    // the generated 7.1 packer agrees on the opcode and length (read only)
    let h = read("driver/src/v3d/generated/v3d_packet_v71_pack.h");
    assert!(h.contains("#define V3D71_CLIPPER_Z_SCALE_AND_OFFSET_NO_GUARDBAND_opcode    112"));
    assert!(h.contains("#define V3D71_CLIPPER_Z_SCALE_AND_OFFSET_NO_GUARDBAND_length      9"));
}

#[test]
fn rust_table_bytes_are_mesas() {
    for r in SMALL.iter().chain(NORMAL.iter()) {
        let p = draw71::translate(&depth_state(*r)).unwrap_or_else(|e| panic!("{r:?}: {}", e.message()));
        let (s, t) = mesa_viewport_z(r[0], r[1]);
        assert_eq!(p.clipper_z_no_guardband, s.abs() < 0.01, "{r:?}");
        assert_eq!(p.clipper_z_packet().pack().to_vec(), mesa_clipper_z(s, t), "{r:?}: the Z clipper packet");
        assert_eq!(p.clipper_z_min_max.pack().to_vec(), mesa_clipz(s, t), "{r:?}: CLIPZ");
    }
}

#[test]
fn c_job_bytes_are_mesas() {
    for ds in [false, true] {
        for r in SMALL.iter().chain(NORMAL.iter()) {
            let job = c_job(&[RGBA8], ds, &[Spec::tri(depth_state(*r))]);
            let bcl = binning(&job.bcl);
            let (s, t) = mesa_viewport_z(r[0], r[1]);
            assert_eq!(bytes_of(bcl, &Z_PACKETS), vec![mesa_clipper_z(s, t)], "{r:?} ds {ds}: the Z clipper packet");
            assert_eq!(bytes_of(bcl, &["CLIPZ"]), vec![mesa_clipz(s, t)], "{r:?} ds {ds}: CLIPZ");
        }
    }
}

#[test]
fn c_job_changes_packet_between_draws() {
    // one job, three draws: small, normal, small. The C job writes the
    // viewport group at every draw (gap G8 of docs/notes/v3d71-fragops.md),
    // so each draw has its own Z clipper packet, Mesa's for its range.
    let ranges = [[0.5f32, 0.5], [0.0, 1.0], [1.0, 1.0]];
    let specs: Vec<Spec> = ranges.iter().map(|r| Spec::tri(depth_state(*r))).collect();
    let job = c_job(&[RGBA8], true, &specs);
    let want: Vec<Vec<u8>> = ranges
        .iter()
        .map(|r| {
            let (s, t) = mesa_viewport_z(r[0], r[1]);
            mesa_clipper_z(s, t)
        })
        .collect();
    assert_eq!(bytes_of(binning(&job.bcl), &Z_PACKETS), want);
}

#[test]
fn rust_and_c_refuse_a_z_scale_that_is_not_finite() {
    for r in [[f32::NAN, 1.0], [0.5, f32::NAN], [f32::INFINITY, 0.0], [0.0, f32::NEG_INFINITY]] {
        assert_eq!(draw71::translate(&depth_state(r)).err(), Some(draw71::Refusal71::ViewportNotFinite), "{r:?}");
        let e = fill_job(&[RGBA8], false, &[Spec::tri(depth_state(r))]).err().unwrap_or_else(|| panic!("{r:?}"));
        assert!(e.contains(draw71::Refusal71::ViewportNotFinite.message()), "{r:?}: {e}");
    }
    // the C job on its own: fill71's state of a normal draw with the Z
    // scale replaced
    let f = fill_job(&[RGBA8], false, &[Spec::tri(depth_state([0.0, 1.0]))]).unwrap();
    let with_scale = |z: f32| {
        let mut st = f.states[0];
        st.vp.scale[2] = z;
        try_build(&f.target, &f.clear, &[Draw { st, prim: V3D_PRIM_TRIANGLES, count: 6, first: 0 }])
    };
    for z in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(with_scale(z).is_err(), "the C job built a Z scale of {z}");
    }
    // a Z scale of 0 and of -0.005 are drawn, with the no-guardband packet
    for z in [0.0f32, -0.005] {
        let o = with_scale(z).unwrap_or_else(|e| panic!("Z scale {z}: refused {e:?}"));
        let bcl = decode_list(&o.bcl, "bcl");
        let t = f.states[0].vp.translate[2];
        assert_eq!(bytes_of(binning(&bcl), &Z_PACKETS), vec![mesa_clipper_z(z, t)], "Z scale {z}");
    }
}

#[test]
fn the_comparison_sees_a_changed_byte() {
    let (s, t) = mesa_viewport_z(0.5, 0.5);
    let p = draw71::translate(&depth_state([0.5, 0.5])).unwrap();
    let mut b = p.clipper_z_packet().pack().to_vec();
    assert_eq!(b, mesa_clipper_z(s, t));
    b[0] = 111;
    assert_ne!(b, mesa_clipper_z(s, t));
    let mut b = p.clipper_z_packet().pack().to_vec();
    b[8] ^= 1;
    assert_ne!(b, mesa_clipper_z(s, t));
}
