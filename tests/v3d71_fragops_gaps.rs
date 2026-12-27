// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The gaps of docs/notes/v3d71-fragops.md section 3 that the 7.1 C job
//! closes, each pinned byte for byte against Mesa's (frag71gaps).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_fragops_gaps
//! ```
//!
//! The method is tests/v3d71_cjob_fragstate.rs's (its harness, XML decoder
//! and `fill71` path are copied here): a `draw71::DrawState` is filled
//! through fill71 into the `V3dJob71State` of one draw on a two-target
//! framebuffer, driver/src/v3d/v3d_job71.c (over v3d_frame.c at
//! `-DV3D_CL_VER=71`) builds the job in a child process
//! (tests/v3d71_backend71_harness.c), and the binning list is decoded with
//! third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml at version 71.
//!
//! No Mesa dump of a mixed-alpha framebuffer exists yet (R-a of the note's
//! section 4 is a source reference, not a `tools/v3d/pi5/gl_*.clif`), so the
//! expected packets come from Mesa 26.2.1's emit code, written out below as
//! [`mesa_blend`] from `v3dx_emit.c` (`v3d_factor` `:34-80`, `emit_rt_blend`
//! `:95-123`, the `BLEND_ENABLES`/`BLEND_CFG` branch `:525-569`,
//! `COLOR_WRITE_MASKS` `:571-585`) and `v3dx_state.c` (`blend_enables`
//! `:148-156`, `blend_dst_alpha_one` `:548-561`). It reads GL enumerants and
//! the XML's enum values only, none of draw71's.
//!
//! * G2, closed: a framebuffer whose targets mix RGBA8 and RGB8, blend on
//!   without independent blend, gets Mesa's two `BLEND_CFG` (the alpha-less
//!   targets' with `dst_alpha_one`, then the others'); fill71 no longer
//!   refuses it. glue71 rewrites the factors only when no target has alpha.
//! * G3, the part closed: `COLOR_WRITE_MASKS` per target when the targets'
//!   masks differ only by the alpha a format lacks, and per-target
//!   `BLEND_CFG` with independent blend when `dst_alpha_one` makes the
//!   targets' factors differ (`v3dx_emit.c:535-539`). Still refused, and
//!   pinned here as refused: GL masks or blend states that differ per
//!   target (tests/v3d71_fill.rs pins those refusals).
//! * One difference from Mesa is kept and asserted: an RGB8 target's nibble
//!   of `COLOR_WRITE_MASKS` disables A (fill71 keeps alpha 1 in its RGBA8
//!   storage, its "Choices" section), where Mesa writes A as the GL mask
//!   says (its state tracker even promotes an RGB mask to RGBA there,
//!   `st_atom_blend.c:258-260`).
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![allow(dead_code)]
#![cfg(feature = "gpu-v3d")]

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
use fill71::{ClearQuad, ColorBuffer, DrawIn, Framebuffer, History, Op, Program};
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("v3d71_fragops_gaps-{}", std::process::id()));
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

/* ---- one draw on a framebuffer of several targets, through fill71 ---------- */

/// Where target `i` sits (G_RT0 and up, clear of G_ZS).
fn g_rt(i: usize) -> u32 {
    G_RT0 + i as u32 * 0x10_0000
}

/// One draw of `st` on a 64x64 framebuffer whose colour targets have the GL
/// sized `formats` (no depth/stencil) through fill71: the job's target, its
/// clear and the draw's state, or fill71's refusal as text.
fn fill_one(
    formats: &[u32],
    mut st: draw71::DrawState,
) -> Result<(V3dJob71Target, V3dJob71Clear, V3dJob71State), String> {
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
    let fb = Framebuffer { width: W, height: H, tile_alloc: G_TILE, flip_y: false, colors: &colors, ds: None };
    let quad = ClearQuad { program: &quad_prog, attr: float_attr(3, 36, G_VTX + 0x100), dummy_addr: G_VTX };
    let jobs = fill71::fill(&fb, record71::BCM2712_D0, &History::NEW, &quad, &ops).map_err(|e| e.to_string())?;
    assert_eq!((jobs.len(), jobs[0].draws.len()), (1, 1));
    Ok((jobs[0].target, jobs[0].clear, jobs[0].draws[0].state))
}

/// The C job's binning list for that draw, decoded, and the state it read.
fn c_job(formats: &[u32], st: draw71::DrawState) -> (Vec<Pk>, V3dJob71State) {
    let (t, c, s) = fill_one(formats, st).unwrap_or_else(|e| panic!("{formats:#x?}: fill71 refused: {e}"));
    assert_eq!(t.rts as usize, formats.len());
    let draw = Draw { st: s, prim: V3D_PRIM_TRIANGLES, count: 6, first: 0 };
    (decode_list(&build(&t, &c, &[draw]).bcl, "bcl"), s)
}

/// Every packet named `name` before the draw packet, in list order.
fn before_draw(ps: &[Pk], name: &str) -> Vec<Pk> {
    let end = ps.iter().position(|p| p.name == "VERTEX_ARRAY_PRIMS").expect("no draw packet");
    ps[..end].iter().filter(|p| p.name == name).cloned().collect()
}

fn one(ps: &[Pk], name: &str) -> Pk {
    let v = before_draw(ps, name);
    assert_eq!(v.len(), 1, "{name}: {v:?}");
    v.into_iter().next().unwrap()
}

fn num_field(p: &Pk, name: &str) -> u64 {
    let v = &p.fields.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("{}: no field {name}", p.name)).1;
    v.parse().unwrap_or_else(|e| panic!("{}.{name} = {v}: {e}", p.name))
}

const BLEND_CFG_FIELDS: [&str; 7] = [
    "Render Target Mask",
    "Color blend mode",
    "Color blend src factor",
    "Color blend dst factor",
    "Alpha blend mode",
    "Alpha blend src factor",
    "Alpha blend dst factor",
];

/// A `BLEND_CFG` as (mask, colour mode, src, dst, alpha mode, src, dst).
fn cfg_of(p: &Pk) -> [u64; 7] {
    BLEND_CFG_FIELDS.map(|f| num_field(p, f))
}

/* ---- Mesa 26.2.1's emit code, written out -------------------------------------- */

/* GL enumerants (GLES2/gl2.h, GLES3/gl3.h) */
const GL_ZERO: u32 = 0;
const GL_ONE: u32 = 1;
const GL_SRC_COLOR: u32 = 0x0300;
const GL_ONE_MINUS_SRC_COLOR: u32 = 0x0301;
const GL_SRC_ALPHA: u32 = 0x0302;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
const GL_DST_ALPHA: u32 = 0x0304;
const GL_ONE_MINUS_DST_ALPHA: u32 = 0x0305;
const GL_DST_COLOR: u32 = 0x0306;
const GL_ONE_MINUS_DST_COLOR: u32 = 0x0307;
const GL_SRC_ALPHA_SATURATE: u32 = 0x0308;
const GL_CONSTANT_COLOR: u32 = 0x8001;
const GL_ONE_MINUS_CONSTANT_COLOR: u32 = 0x8002;
const GL_CONSTANT_ALPHA: u32 = 0x8003;
const GL_ONE_MINUS_CONSTANT_ALPHA: u32 = 0x8004;
const GL_FUNC_ADD: u32 = 0x8006;
const GL_MIN: u32 = 0x8007;
const GL_MAX: u32 = 0x8008;
const GL_FUNC_SUBTRACT: u32 = 0x800A;
const GL_FUNC_REVERSE_SUBTRACT: u32 = 0x800B;

/// One target's glBlendEquationSeparate / glBlendFuncSeparate, GL enums.
#[derive(Clone, Copy, Debug)]
struct GlBlend {
    rgb_eq: u32,
    rgb_src: u32,
    rgb_dst: u32,
    a_eq: u32,
    a_src: u32,
    a_dst: u32,
}

/// `v3d_factor` (v3dx_emit.c:34-80) of the pipe factor the state tracker
/// makes of a GL factor, as the XML's `Blend Factor` value
/// (v3d_packet.xml:14-30).
fn v3d_factor(gl: u32, dst_alpha_one: bool) -> u64 {
    match gl {
        GL_ZERO => 0,
        GL_ONE => 1,
        GL_SRC_COLOR => 2,
        GL_ONE_MINUS_SRC_COLOR => 3,
        GL_DST_COLOR => 4,
        GL_ONE_MINUS_DST_COLOR => 5,
        GL_SRC_ALPHA => 6,
        GL_ONE_MINUS_SRC_ALPHA => 7,
        GL_DST_ALPHA if dst_alpha_one => 1,
        GL_DST_ALPHA => 8,
        GL_ONE_MINUS_DST_ALPHA if dst_alpha_one => 0,
        GL_ONE_MINUS_DST_ALPHA => 9,
        GL_CONSTANT_COLOR => 10,
        GL_ONE_MINUS_CONSTANT_COLOR => 11,
        GL_CONSTANT_ALPHA => 12,
        GL_ONE_MINUS_CONSTANT_ALPHA => 13,
        GL_SRC_ALPHA_SATURATE if dst_alpha_one => 0,
        GL_SRC_ALPHA_SATURATE => 14,
        _ => panic!("not a GL ES blend factor: {gl:#x}"),
    }
}

/// The XML's `Blend Mode` value (v3d_packet.xml:32-37) of a GL equation.
fn v3d_mode(gl: u32) -> u64 {
    match gl {
        GL_FUNC_ADD => 0,
        GL_FUNC_SUBTRACT => 1,
        GL_FUNC_REVERSE_SUBTRACT => 2,
        GL_MIN => 3,
        GL_MAX => 4,
        _ => panic!("not a GL ES blend equation: {gl:#x}"),
    }
}

/// `emit_rt_blend` (v3dx_emit.c:95-123) of one target's state. The state
/// tracker hands ONE, ONE for MIN and MAX (st_atom_blend.c:294-299, :310-315).
fn emit_rt_blend(b: &GlBlend, rt_mask: u64, dst_alpha_one: bool) -> [u64; 7] {
    let minmax = |eq: u32| matches!(eq, GL_MIN | GL_MAX);
    let (rs, rd) = if minmax(b.rgb_eq) { (GL_ONE, GL_ONE) } else { (b.rgb_src, b.rgb_dst) };
    let (as_, ad) = if minmax(b.a_eq) { (GL_ONE, GL_ONE) } else { (b.a_src, b.a_dst) };
    [
        rt_mask,
        v3d_mode(b.rgb_eq),
        v3d_factor(rs, dst_alpha_one),
        v3d_factor(rd, dst_alpha_one),
        v3d_mode(b.a_eq),
        v3d_factor(as_, dst_alpha_one),
        v3d_factor(ad, dst_alpha_one),
    ]
}

/// `max_rts` at V3D_VERSION 71 (`V3D_MAX_RENDER_TARGETS`, v3d_limits.h).
const MAX_RTS: u32 = 8;

/// Mesa's `BLEND_ENABLES` mask and `BLEND_CFG` packets (v3dx_emit.c:525-569)
/// for the targets' blend states `rt` (`None`: blend off; without
/// independent blend only `rt[0]` is read), the framebuffer's
/// `blend_dst_alpha_one` (v3dx_state.c:548-561) and `nr_cbufs`.
fn mesa_blend(rt: &[Option<GlBlend>], independent: bool, dst_alpha_one: u64, nr_cbufs: u32) -> (u64, Vec<[u64; 7]>) {
    let all = (1u64 << MAX_RTS) - 1;
    /* v3d_create_blend_state, v3dx_state.c:148-156 */
    let enables = if independent {
        rt.iter().enumerate().fold(0, |m, (i, b)| m | (u64::from(b.is_some()) << i))
    } else if rt[0].is_some() {
        all
    } else {
        0
    };
    if enables == 0 {
        return (0, vec![]);
    }
    let mut cfgs = vec![];
    if independent {
        for (i, b) in rt.iter().enumerate() {
            if let Some(b) = b {
                cfgs.push(emit_rt_blend(b, 1 << i, dst_alpha_one & (1 << i) != 0));
            }
        }
    } else if dst_alpha_one != 0 && dst_alpha_one.count_ones() < nr_cbufs {
        let b = rt[0].as_ref().unwrap();
        cfgs.push(emit_rt_blend(b, all & dst_alpha_one, true));
        cfgs.push(emit_rt_blend(b, all & !dst_alpha_one, false));
    } else {
        cfgs.push(emit_rt_blend(rt[0].as_ref().unwrap(), all, dst_alpha_one != 0));
    }
    (enables, cfgs)
}

/// Mesa's `COLOR_WRITE_MASKS` (v3dx_emit.c:571-585) for the targets' GL
/// masks (bit 0 R .. bit 3 A; without independent blend `masks[0]` for
/// every target).
fn mesa_write_masks(masks: &[u8], independent: bool) -> u64 {
    (0..MAX_RTS as usize).fold(0, |w, i| {
        let m = if independent { masks.get(i).copied().unwrap_or(0xf) } else { masks[0] };
        w | (u64::from(!m & 0xf) << (4 * i))
    })
}

/// fill71's kept difference: the nibble of a target without alpha also
/// disables A (fill71's "Choices": its RGBA8 storage keeps alpha 1). When
/// no target has alpha, the one-state form writes that one mask into all
/// eight nibbles, the targets without a buffer included.
fn alpha_kept(formats: &[u32]) -> u64 {
    if formats.iter().all(|&f| f == fill71::GL_RGB8) {
        return 0x8888_8888;
    }
    formats.iter().enumerate().fold(0, |w, (i, &f)| w | (u64::from(f == fill71::GL_RGB8) << (4 * i + 3)))
}

/// `blend_dst_alpha_one` of `formats`.
fn dst_alpha_one_of(formats: &[u32]) -> u64 {
    formats.iter().enumerate().fold(0, |m, (i, &f)| m | (u64::from(f == fill71::GL_RGB8) << i))
}

fn draw_eq(b: &GlBlend) -> draw71::BlendEq {
    let f = |gl| draw71::blend_factor_from_gl(gl).unwrap();
    let m = |gl| draw71::blend_mode_from_gl(gl).unwrap();
    draw71::BlendEq {
        rgb_mode: m(b.rgb_eq),
        rgb_src: f(b.rgb_src),
        rgb_dst: f(b.rgb_dst),
        alpha_mode: m(b.a_eq),
        alpha_src: f(b.a_src),
        alpha_dst: f(b.a_dst),
    }
}

/// The draw state of `rt` on `formats` (glue71's form: the GL factors).
fn state(formats: &[u32], rt: &[Option<GlBlend>], independent: bool) -> draw71::DrawState {
    let mut st = draw71::DrawState::gl_default(W, H, false, formats.len() as u32);
    st.independent_blend = independent;
    for (t, b) in st.targets.iter_mut().zip(rt) {
        if let Some(b) = b {
            t.blend_enable = true;
            t.blend = draw_eq(b);
        }
    }
    st
}

/// The C job's blend packets and masks for `rt` on `formats` against
/// [`mesa_blend`] and [`mesa_write_masks`] (with fill71's kept alpha), and
/// against draw71's own packing of the same state.
fn check_blend(formats: &[u32], rt: &[Option<GlBlend>], independent: bool) -> V3dJob71State {
    let what = format!("{formats:#x?} {rt:?} independent {independent}");
    let st = state(formats, rt, independent);
    let (bcl, s) = c_job(formats, st);
    let (enables, cfgs) = mesa_blend(rt, independent, dst_alpha_one_of(formats), formats.len() as u32);
    assert_eq!(num_field(&one(&bcl, "BLEND_ENABLES"), "Mask"), enables, "{what}: BLEND_ENABLES");
    let ours: Vec<[u64; 7]> = before_draw(&bcl, "BLEND_CFG").iter().map(cfg_of).collect();
    assert_eq!(ours, cfgs, "{what}: BLEND_CFG, in Mesa's order");
    assert_eq!(num_field(&one(&bcl, "CFG_BITS"), "Blend enable"), u64::from(enables != 0), "{what}: CFG_BITS");
    let masks = [0xfu8; 8];
    let wm = num_field(&one(&bcl, "COLOR_WMASKS"), "Mask");
    assert_eq!(wm, mesa_write_masks(&masks, independent) | alpha_kept(formats), "{what}: COLOR_WMASKS");

    /* draw71's packets for the state fill71 completed are the same bytes */
    let mut full = st;
    full.nr_targets = formats.len() as u32;
    for (t, &f) in full.targets.iter_mut().zip(formats) {
        t.has_alpha = f != fill71::GL_RGB8;
    }
    let pk = draw71::translate(&full).unwrap();
    assert_eq!(one(&bcl, "BLEND_ENABLES"), packed(&pk.blend_enables.pack()), "{what}: draw71 BLEND_ENABLES");
    let p: Vec<Pk> = pk.blend_cfg[..pk.blend_cfg_count].iter().map(|c| packed(&c.unwrap().pack())).collect();
    assert_eq!(before_draw(&bcl, "BLEND_CFG"), p, "{what}: draw71 BLEND_CFG");
    s
}

const RGBA8: u32 = fill71::GL_RGBA8;
const RGB8: u32 = fill71::GL_RGB8;

/// The equations the cases blend with: destination alpha read by the colour
/// factors, SRC_ALPHA_SATURATE with ONE_MINUS_DST_ALPHA under SUBTRACT, an
/// equation with no destination alpha, and MIN/MAX (ONE, ONE).
const EQS: [GlBlend; 4] = [
    GlBlend {
        rgb_eq: GL_FUNC_ADD,
        rgb_src: GL_DST_ALPHA,
        rgb_dst: GL_ONE_MINUS_DST_ALPHA,
        a_eq: GL_FUNC_ADD,
        a_src: GL_SRC_ALPHA,
        a_dst: GL_ONE_MINUS_SRC_ALPHA,
    },
    GlBlend {
        rgb_eq: GL_FUNC_SUBTRACT,
        rgb_src: GL_SRC_ALPHA_SATURATE,
        rgb_dst: GL_ONE_MINUS_DST_ALPHA,
        a_eq: GL_FUNC_ADD,
        a_src: GL_DST_ALPHA,
        a_dst: GL_ZERO,
    },
    GlBlend {
        rgb_eq: GL_FUNC_ADD,
        rgb_src: GL_SRC_ALPHA,
        rgb_dst: GL_ONE_MINUS_SRC_ALPHA,
        a_eq: GL_FUNC_ADD,
        a_src: GL_ONE,
        a_dst: GL_ZERO,
    },
    GlBlend {
        rgb_eq: GL_MIN,
        rgb_src: GL_DST_ALPHA,
        rgb_dst: GL_ONE,
        a_eq: GL_MAX,
        a_src: GL_ONE_MINUS_DST_ALPHA,
        a_dst: GL_ONE,
    },
];

/* ---- G2 -------------------------------------------------------------------------- */

#[test]
fn g2_mixed_alpha_targets_get_two_blend_cfg() {
    // v3dx_emit.c:540-558: some but not all targets lack alpha, no
    // independent blend: the alpha-less targets' packet first, with
    // dst_alpha_one, then the others' (masks 0xff & bits, 0xff & ~bits)
    for formats in [&[RGBA8, RGB8][..], &[RGB8, RGBA8], &[RGBA8, RGB8, RGBA8, RGB8], &[RGB8, RGB8, RGBA8]] {
        for eq in &EQS {
            let s = check_blend(formats, &[Some(*eq)], false);
            assert!(s.per_rt, "{formats:#x?}: the per-target form");
            assert_eq!(s.n_blend_cfg, 2);
        }
    }
    // the first case's bytes, written out: RGBA8 + RGB8, DST_ALPHA /
    // ONE_MINUS_DST_ALPHA (colour), SRC_ALPHA / ONE_MINUS_SRC_ALPHA (alpha)
    let (bcl, _) = c_job(&[RGBA8, RGB8], state(&[RGBA8, RGB8], &[Some(EQS[0])], false));
    let cfgs: Vec<[u64; 7]> = before_draw(&bcl, "BLEND_CFG").iter().map(cfg_of).collect();
    assert_eq!(cfgs, vec![[0x02, 0, 1, 0, 0, 6, 7], [0xfd, 0, 8, 9, 0, 6, 7]]);
}

#[test]
fn g2_uniform_framebuffers_keep_one_blend_cfg() {
    // all with alpha, or none (glue71 has rewritten the factors: v3d_factor
    // with dst_alpha_one, which Mesa's one packet also applies,
    // v3dx_emit.c:559-562): one packet for all eight targets
    for formats in [&[RGBA8][..], &[RGBA8, RGBA8], &[RGB8], &[RGB8, RGB8]] {
        let rgb = formats.iter().all(|&f| f == RGB8);
        for eq in &EQS {
            let mut eq = *eq;
            if rgb {
                let w = |gl: u32| match gl {
                    GL_DST_ALPHA => GL_ONE,
                    GL_ONE_MINUS_DST_ALPHA | GL_SRC_ALPHA_SATURATE => GL_ZERO,
                    g => g,
                };
                (eq.rgb_src, eq.rgb_dst, eq.a_src, eq.a_dst) = (w(eq.rgb_src), w(eq.rgb_dst), w(eq.a_src), w(eq.a_dst));
            }
            let s = check_blend(formats, &[Some(eq)], false);
            assert!(!s.per_rt, "{formats:#x?}: the one-state form");
        }
    }
    // a framebuffer without alpha with the GL factors is still draw71's
    // refusal (tests/v3d71_draw.rs pins it): glue71 rewrites before
    let r = fill_one(&[RGB8, RGB8], state(&[RGB8, RGB8], &[Some(EQS[0])], false));
    assert!(r.as_ref().is_err_and(|e| e.starts_with("draw71:") && e.contains("destination alpha")), "{r:?}");
}

#[test]
fn g2_glue71_rewrites_only_a_framebuffer_without_alpha() {
    use backend::*;
    let mut d = GlesDraw::ZERO;
    (d.target_gpu, d.target_w, d.target_h) = (u64::from(g_rt(0)), W, H);
    (d.target_format, d.target_alpha_bits) = (GLES_SURF_RGBA8888, 0);
    d.num_targets = 1;
    (d.samples, d.color_write, d.color_mask) = (1, true, 0xf);
    d.blend = true;
    (d.blend_src_rgb, d.blend_dst_rgb, d.blend_src_alpha, d.blend_dst_alpha) = (4, 0x14, 3, 0x13);
    d.viewport = [0, 0, W as i32, H as i32];
    d.depth_range = [0.0, 1.0];
    let ds = glue71::DsPlace { gl_format: None, address: G_ZS, memory_format: 0, height_in_ub: 8 };
    // one RGB8 target: v3d_factor's dst_alpha_one, as before
    let f = glue71::frame(&d, ds).unwrap();
    let b = glue71::draw_state(&d, &f).unwrap().targets[0].blend;
    assert_eq!((b.rgb_src, b.rgb_dst), (draw71::BlendFactor::One, draw71::BlendFactor::Zero));
    // RGB8 (attachment 0) and RGBA8: the GL factors, split by draw71
    d.num_targets = 2;
    d.targets[1] = GlesDrawTarget { gpu: u64::from(g_rt(1)), w: W, h: H, format: GLES_SURF_RGBA8888, out_shift: 0 };
    let f = glue71::frame(&d, ds).unwrap();
    assert_eq!((f.colors[0].gl_format, f.colors[1].gl_format), (RGB8, RGBA8));
    let st = glue71::draw_state(&d, &f).unwrap();
    let b = st.targets[0].blend;
    assert_eq!((b.rgb_src, b.rgb_dst), (draw71::BlendFactor::DstAlpha, draw71::BlendFactor::InvDstAlpha));
    let (bcl, _) = c_job(&[RGB8, RGBA8], st);
    let eq = GlBlend {
        rgb_eq: GL_FUNC_ADD,
        rgb_src: GL_DST_ALPHA,
        rgb_dst: GL_ONE_MINUS_DST_ALPHA,
        a_eq: GL_FUNC_ADD,
        a_src: GL_SRC_ALPHA,
        a_dst: GL_ONE_MINUS_SRC_ALPHA,
    };
    let (_, want) = mesa_blend(&[Some(eq)], false, 0b01, 2);
    let ours: Vec<[u64; 7]> = before_draw(&bcl, "BLEND_CFG").iter().map(cfg_of).collect();
    assert_eq!(ours, want, "Mesa's two packets for RGB8 + RGBA8");
}

/* ---- G3 (the part closed) ------------------------------------------------------- */

#[test]
fn g3_masks_that_differ_by_a_missing_alpha_are_written_per_target() {
    // no blend, every channel: fill71's per-target masks are 0xf and 0x7;
    // it used to refuse them ("one colour write mask")
    for formats in [&[RGBA8, RGB8][..], &[RGB8, RGBA8, RGBA8]] {
        let (bcl, s) = c_job(formats, state(formats, &[None], false));
        assert!(s.per_rt);
        assert_eq!(num_field(&one(&bcl, "BLEND_ENABLES"), "Mask"), 0);
        assert!(before_draw(&bcl, "BLEND_CFG").is_empty());
        let wm = num_field(&one(&bcl, "COLOR_WMASKS"), "Mask");
        assert_eq!(wm, mesa_write_masks(&[0xf], false) | alpha_kept(formats), "{formats:#x?}");
    }
    // the written-out value of RGBA8 + RGB8: only RT 1's A is off
    let (bcl, _) = c_job(&[RGBA8, RGB8], state(&[RGBA8, RGB8], &[None], false));
    assert_eq!(num_field(&one(&bcl, "COLOR_WMASKS"), "Mask"), 0x0000_0080);
}

#[test]
fn g3_independent_blend_takes_each_targets_dst_alpha_one() {
    // v3dx_emit.c:535-539: one packet per target, each with its own
    // dst_alpha_one; the GL states agree, the packets do not
    for formats in [&[RGBA8, RGB8][..], &[RGB8, RGBA8, RGB8]] {
        for eq in &EQS[..2] {
            let rt = vec![Some(*eq); formats.len()];
            let s = check_blend(formats, &rt, true);
            assert!(s.per_rt);
            assert_eq!(s.n_blend_cfg as usize, formats.len());
        }
    }
}

#[test]
fn g3_differing_gl_states_are_still_refused() {
    // the open part of G3: masks or blend states that differ per target in
    // GL (tests/v3d71_fill.rs pins the same refusals)
    let mut st = state(&[RGBA8, RGB8], &[None, None], true);
    st.targets[1].color_mask = 0x1;
    let r = fill_one(&[RGBA8, RGB8], st);
    assert!(r.as_ref().is_err_and(|e| e.contains("one colour write mask")), "{r:?}");
    let st = state(&[RGBA8, RGBA8], &[Some(EQS[2]), None], true);
    let r = fill_one(&[RGBA8, RGBA8], st);
    assert!(r.as_ref().is_err_and(|e| e.contains("one blend state")), "{r:?}");
}

#[test]
fn one_state_form_is_unchanged_for_a_single_target() {
    // every per-target field stays zero where the one-state form writes
    // the draw: the bytes of tests/v3d71_cjob_fragstate.rs's cases
    for formats in [&[RGBA8][..], &[RGB8], &[RGBA8, RGBA8]] {
        for rt in [&[None][..], &[Some(EQS[2])]] {
            let (_, _, s) = fill_one(formats, state(formats, rt, false)).unwrap();
            assert!(!s.per_rt && s.n_blend_cfg == 0 && s.blend_enables == 0 && s.write_masks == 0, "{formats:#x?}");
        }
    }
}

/// draw71's packed packet, decoded the same way (opcode byte first).
fn packed(bytes: &[u8]) -> Pk {
    let v = decode_list(bytes, "packed");
    assert_eq!(v.len(), 1);
    v.into_iter().next().unwrap()
}
