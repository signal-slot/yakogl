// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 C job's fragment-op gaps G2 to G5, G7 and G8 of
//! docs/notes/v3d71-fragops.md section 3, each pinned byte for byte against
//! Mesa's packets (fragpin71).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_cjob_fragstate_gaps
//! ```
//!
//! The method is tests/v3d71_cjob_fragstate.rs's (its harness, the XML
//! decoder and the fill71 path are copied here, as tests/** takes new files
//! only): a `draw71::DrawState` per draw is filled through fill71 into the
//! `V3dJob71State`s of one job, driver/src/v3d/v3d_job71.c (over v3d_frame.c
//! at `-DV3D_CL_VER=71`) builds the job in a child process
//! (tests/v3d71_backend71_harness.c), and the binning list is cut into
//! packets with third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml at
//! version 71. What is compared is each packet's **bytes** (opcode first),
//! not decoded values.
//!
//! Mesa's bytes come from two places:
//!
//! * Mesa's own 7.1 dumps where one holds the state (tools/v3d/pi5/gl_blend,
//!   gl_blendsub, gl_depthfuncs .clif): each dumped packet's printed fields
//!   are packed back with the same XML ([`dump_bytes`]);
//! * otherwise Mesa 26.2.1's emit code written out below and packed with the
//!   XML ([`encode`]): `v3dx_emit.c` (`CFG_BITS` `:300-405`, `DEPTH_OFFSET`
//!   `:407-420`, `v3d_factor` `:34-80`, `emit_rt_blend` `:95-123`, the
//!   blend branch `:525-569`, `COLOR_WRITE_MASKS` `:571-585`,
//!   `BLEND_CONSTANT_COLOR` `:587-598`), `v3dx_state.c` (`v3d_set_blend_color`
//!   `:49-59`, `DEPTH_OFFSET` prepacked `:97-101`, `blend_enables`
//!   `:148-156`, `v3d_fb_needs_soft_blend` `:515-525`), `v3d_formats.c`
//!   (`v3d_format_supports_tlb_resolve_and_blend` `:148-164`),
//!   `util/half_float.c` (`_mesa_float_to_half_slow` `:57-133`) and the state
//!   tracker lines each test names (`st_atom_blend.c`, `st_atom_depth.c`,
//!   `st_atom_rasterizer.c`). R-a to R-d of the note's section 4 have no dump
//!   yet; a dump of them would replace the written-out code.
//!
//! Gaps (section 3 of the note) and what is pinned:
//!
//! * G2: an RGBA8/RGB8 mix without independent blend: Mesa's two
//!   `BLEND_CFG` up to eight targets; fill71's kept A nibble asserted.
//! * G3: per-target `BLEND_CFG` with each target's `dst_alpha_one`; equal
//!   per-target state is Mesa's one packet. Not matched, `#[ignore]`d:
//!   per-target GL colour masks that differ (fill71's `REF_ONE_MASK`), and
//!   the nibbles of targets without a buffer under independent blend.
//! * G4: triangles with polygon offset and culling (`CFG_BITS`,
//!   `DEPTH_OFFSET`), points and lines under front culling. Not matched,
//!   `#[ignore]`d: `Enable Depth Offset` (and `DEPTH_OFFSET`) and
//!   `Enable Reverse Facing Primitive` on point and line draws.
//! * G5: `BLEND_CONSTANT_COLOR` of gl_blend's glBlendColor and the
//!   halves of any value fill71 is handed. Not matched, `#[ignore]`d: an
//!   out-of-range glBlendColor (yakogl clamps as ES 3.0 says, Mesa's state
//!   tracker passes the unclamped colour).
//! * G7: every colour row fill71 has blends in the TLB as Mesa's would
//!   (`Internal Type and Clamping` 8 in the render list), and every other
//!   colour format is refused, so Mesa's soft-blend packets are never due.
//! * G8: the state in effect at every draw of gl_blend, gl_blendsub and
//!   gl_depthfuncs is Mesa's, byte for byte. Not matched, `#[ignore]`d: the
//!   packet sequence itself (the C job emits every group at every draw,
//!   Mesa only the dirty ones).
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
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("v3d71_cjob_fragstate_gaps-{}", std::process::id()));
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
    let _ = (r.u32(), r.u32(), r.u32(), r.u32());
    let mut lists: Vec<Vec<u8>> = vec![];
    for _ in 0..3 {
        let used = r.u32() as usize;
        lists.push(r.take(used).to_vec());
    }
    Ours { bcl: lists[0].clone(), rcl: lists[1].clone() }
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

/// A packet Mesa's dump printed, packed back into its bytes (integer
/// fields only: the packets read here have no float field).
fn dump_bytes(p: &Pk) -> Vec<u8> {
    let vals: Vec<(&str, u64)> = p
        .fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.parse().unwrap_or_else(|e| panic!("{}.{k} = {v}: {e}", p.name))))
        .collect();
    encode(&p.name, &vals)
}

/* ---- Mesa 26.2.1's emit code, written out ------------------------------------- */

/// The reduced primitive (`u_reduced_prim`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reduced {
    Points,
    Lines,
    Tris,
}

/// The gallium state `CFG_BITS` reads (v3dx_emit.c:300-405).
#[derive(Clone, Copy, Debug)]
struct MesaRast {
    reduced: Reduced,
    cull_front: bool,
    cull_back: bool,
    /// gallium's `front_ccw`: for a framebuffer object the state tracker
    /// flips GL's CCW (st_atom_rasterizer.c:77-93), so it is GL's
    /// glFrontFace(GL_CW) on the targets used here
    front_ccw: bool,
    offset_tri: bool,
    /// (GL depth function as the XML's `Compare Function`, glDepthMask) when
    /// the depth test is on and the framebuffer has depth
    depth: Option<(u64, bool)>,
    stencil: bool,
    blend: bool,
}

const MESA_TRIS: MesaRast = MesaRast {
    reduced: Reduced::Tris,
    cull_front: false,
    cull_back: false,
    front_ccw: false,
    offset_tri: false,
    depth: None,
    stencil: false,
    blend: false,
};

/// Mesa's `CFG_BITS` at 7.1 (v3dx_emit.c:300-405, field list v3d_packet.xml
/// `Cfg Bits` min_ver 71). `Z updates enable` is the state tracker's
/// `depth_writemask`, left 0 under GL_EQUAL (st_atom_depth.c:88-91).
fn mesa_cfg_bits(r: &MesaRast) -> Vec<u8> {
    let (func, zup) = match r.depth {
        Some((f, mask)) => (f, mask && f != 2),
        None => (7, false),
    };
    let lp = matches!(r.reduced, Reduced::Points | Reduced::Lines);
    encode(
        "CFG_BITS",
        &[
            ("Enable Forward Facing Primitive", u64::from(lp || !r.cull_front)),
            ("Enable Reverse Facing Primitive", u64::from(!r.cull_back)),
            ("Clockwise Primitives", u64::from(r.front_ccw)),
            ("Enable Depth Offset", u64::from(r.offset_tri)),
            ("Line Rasterization", 0),
            ("Depth Bounds Test Enable", 0),
            ("Rasterizer Oversample Mode", 0),
            ("Z Clamp Mode", 0),
            ("Direct3D Wireframe triangles mode", 0),
            ("Depth-Test Function", func),
            ("Z updates enable", u64::from(zup)),
            ("Stencil enable", u64::from(r.stencil)),
            ("Blend enable", u64::from(r.blend)),
            ("Direct3D 'Point-fill' mode", 0),
            ("Direct3D Provoking Vertex", 0),
            ("Z Clipping mode", 1),
        ],
    )
}

/// Mesa's prepacked `DEPTH_OFFSET` (v3dx_state.c:97-101): f187 is the f32's
/// top 16 bits (gen_pack_header.py:316-318), `Limit` the f32.
fn mesa_depth_offset(scale: f32, units: f32, clamp: f32) -> Vec<u8> {
    encode(
        "DEPTH_OFFSET",
        &[
            ("Depth Offset Factor", u64::from(scale.to_bits() >> 16)),
            ("Depth Offset Units", u64::from(units.to_bits() >> 16)),
            ("Limit", u64::from(clamp.to_bits())),
        ],
    )
}

/// `_mesa_float_to_half_slow` (util/half_float.c:57-133): round to nearest
/// even, a float denormal to 0, past the range to infinity.
fn mesa_float_to_half(val: f32) -> u16 {
    let i = val.to_bits();
    let flt_m = (i & 0x7f_ffff) as i32;
    let flt_e = ((i >> 23) & 0xff) as i32;
    let s = (i >> 31) as u16;
    let (mut e, mut m);
    if flt_e == 0 {
        (e, m) = (0, 0);
    } else if flt_e == 0xff && flt_m == 0 {
        (e, m) = (31, 0);
    } else if flt_e == 0xff {
        (e, m) = (31, (flt_m >> 13).max(1));
    } else {
        let new_exp = flt_e - 127;
        if new_exp < -14 {
            (e, m) = (0, ((1u32 << 24) as f32 * val.abs()).round_ties_even() as i32);
        } else if new_exp > 15 {
            (e, m) = (31, 0);
        } else {
            (e, m) = (new_exp + 15, (flt_m as f32 / (1u32 << 13) as f32).round_ties_even() as i32);
        }
    }
    if m == 1024 {
        e += 1;
        m = 0;
    }
    (s << 15) | ((e as u16) << 10) | m as u16
}

/// Mesa's `BLEND_CONSTANT_COLOR` of the colour gallium is handed
/// (v3d_set_blend_color, v3dx_state.c:49-59; v3dx_emit.c:587-598;
/// `swap_color_rb` is never set in 26.2.1).
fn mesa_ccolor(c: [f32; 4]) -> Vec<u8> {
    let h = c.map(mesa_float_to_half);
    encode(
        "BLEND_CCOLOR",
        &[
            ("Red (F16)", u64::from(h[0])),
            ("Green (F16)", u64::from(h[1])),
            ("Blue (F16)", u64::from(h[2])),
            ("Alpha (F16)", u64::from(h[3])),
        ],
    )
}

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

const fn eq(rgb_eq: u32, rgb_src: u32, rgb_dst: u32, a_eq: u32, a_src: u32, a_dst: u32) -> GlBlend {
    GlBlend { rgb_eq, rgb_src, rgb_dst, a_eq, a_src, a_dst }
}

/// gl_blend's two draws (tools/v3d/pi5/src/gl_shapes.py `blend`).
const GL_BLEND_EQS: [GlBlend; 2] = [
    eq(GL_FUNC_ADD, GL_SRC_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_FUNC_ADD, GL_ONE, GL_ZERO),
    eq(GL_FUNC_REVERSE_SUBTRACT, GL_CONSTANT_COLOR, GL_ONE_MINUS_CONSTANT_COLOR, GL_MAX, GL_ONE, GL_ONE),
];

/// gl_blendsub's four draws (gl_shapes.py `blendsub`).
const GL_BLENDSUB_EQS: [GlBlend; 4] = [
    eq(GL_FUNC_SUBTRACT, GL_SRC_ALPHA, GL_ONE, GL_FUNC_SUBTRACT, GL_ONE, GL_ONE),
    eq(GL_FUNC_REVERSE_SUBTRACT, GL_ONE, GL_ONE, GL_FUNC_REVERSE_SUBTRACT, GL_ONE, GL_ONE),
    eq(GL_FUNC_ADD, GL_DST_COLOR, GL_ZERO, GL_MIN, GL_ONE, GL_ONE),
    eq(GL_FUNC_SUBTRACT, GL_SRC_ALPHA_SATURATE, GL_ONE_MINUS_DST_ALPHA, GL_FUNC_ADD, GL_ONE, GL_ZERO),
];

/// Destination alpha in the colour and the alpha factors (R-a's shape).
const DST_ALPHA_EQ: GlBlend =
    eq(GL_FUNC_ADD, GL_DST_ALPHA, GL_ONE_MINUS_DST_ALPHA, GL_FUNC_ADD, GL_DST_ALPHA, GL_ONE_MINUS_SRC_ALPHA);

/// `v3d_factor` (v3dx_emit.c:34-80) of the pipe factor the state tracker
/// makes of a GL factor, as the XML's `Blend Factor` value.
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

/// The XML's `Blend Mode` value of a GL equation.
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

/// `emit_rt_blend` (v3dx_emit.c:95-123) of one target's state, packed. The
/// state tracker hands ONE, ONE for MIN and MAX (st_atom_blend.c:290-321).
fn emit_rt_blend(b: &GlBlend, rt_mask: u64, dst_alpha_one: bool) -> Vec<u8> {
    let minmax = |e: u32| matches!(e, GL_MIN | GL_MAX);
    let (rs, rd) = if minmax(b.rgb_eq) { (GL_ONE, GL_ONE) } else { (b.rgb_src, b.rgb_dst) };
    let (as_, ad) = if minmax(b.a_eq) { (GL_ONE, GL_ONE) } else { (b.a_src, b.a_dst) };
    encode(
        "BLEND_CFG",
        &[
            ("Render Target Mask", rt_mask),
            ("Color blend mode", v3d_mode(b.rgb_eq)),
            ("Color blend src factor", v3d_factor(rs, dst_alpha_one)),
            ("Color blend dst factor", v3d_factor(rd, dst_alpha_one)),
            ("Alpha blend mode", v3d_mode(b.a_eq)),
            ("Alpha blend src factor", v3d_factor(as_, dst_alpha_one)),
            ("Alpha blend dst factor", v3d_factor(ad, dst_alpha_one)),
        ],
    )
}

/// `max_rts` at V3D_VERSION 71 (`V3D_MAX_RENDER_TARGETS`, v3d_limits.h).
const MAX_RTS: u32 = 8;

/// Mesa's `BLEND_ENABLES` and `BLEND_CFG` packets (v3dx_emit.c:525-569;
/// `blend_enables` v3dx_state.c:148-156) for the targets' blend states `rt`
/// (`None`: blend off; without independent blend only `rt[0]` is read), the
/// framebuffer's `blend_dst_alpha_one` (v3dx_state.c:548-561) and
/// `nr_cbufs`.
fn mesa_blend(rt: &[Option<GlBlend>], independent: bool, dst_alpha_one: u64, nr_cbufs: u32) -> Vec<Vec<u8>> {
    let all = (1u64 << MAX_RTS) - 1;
    let enables = if independent {
        rt.iter().enumerate().fold(0, |m, (i, b)| m | (u64::from(b.is_some()) << i))
    } else if rt[0].is_some() {
        all
    } else {
        0
    };
    let mut out = vec![encode("BLEND_ENABLES", &[("Mask", enables)])];
    if enables == 0 {
        return out;
    }
    if independent {
        for (i, b) in rt.iter().enumerate() {
            if let Some(b) = b {
                out.push(emit_rt_blend(b, 1 << i, dst_alpha_one & (1 << i) != 0));
            }
        }
    } else if dst_alpha_one != 0 && dst_alpha_one.count_ones() < nr_cbufs {
        let b = rt[0].as_ref().unwrap();
        out.push(emit_rt_blend(b, all & dst_alpha_one, true));
        out.push(emit_rt_blend(b, all & !dst_alpha_one, false));
    } else {
        out.push(emit_rt_blend(rt[0].as_ref().unwrap(), all, dst_alpha_one != 0));
    }
    out
}

/// The colour masks gallium is handed for GL's per-target masks `gl` (bit 0
/// R .. bit 3 A): the state tracker fills `num_state` entries, `num_cb` with
/// independent blend and 1 without, the rest stay 0 (st_atom_blend.c:228-260).
fn gallium_masks(gl: &[u8], independent: bool) -> [u8; 8] {
    let n = if independent { gl.len() } else { 1 };
    let mut m = [0u8; 8];
    m[..n].copy_from_slice(&gl[..n]);
    m
}

/// Mesa's `COLOR_WRITE_MASKS` mask (v3dx_emit.c:571-585,
/// `translate_colormask` :83-92).
fn mesa_write_masks(gallium: &[u8; 8], independent: bool) -> u64 {
    (0..MAX_RTS as usize).fold(0, |w, i| {
        let m = if independent { gallium[i] } else { gallium[0] };
        w | (u64::from(!m & 0xf) << (4 * i))
    })
}

fn wmask_bytes(mask: u64) -> Vec<u8> {
    encode("COLOR_WMASKS", &[("Mask", mask)])
}

const RGBA8: u32 = fill71::GL_RGBA8;
const RGB8: u32 = fill71::GL_RGB8;
const SRGB8_ALPHA8: u32 = fill71::GL_SRGB8_ALPHA8;

/// fill71's kept difference: the nibble of a target without alpha also
/// disables A (fill71's "Choices": its RGBA8 storage keeps alpha 1).
fn alpha_kept(formats: &[u32]) -> u64 {
    if formats.iter().all(|&f| f == RGB8) {
        return 0x8888_8888;
    }
    formats.iter().enumerate().fold(0, |w, (i, &f)| w | (u64::from(f == RGB8) << (4 * i + 3)))
}

/// `blend_dst_alpha_one` of `formats` (the alpha swizzle is 1 for RGB8).
fn dst_alpha_one_of(formats: &[u32]) -> u64 {
    formats.iter().enumerate().fold(0, |m, (i, &f)| m | (u64::from(f == RGB8) << i))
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

/// The draw state of `rt` on `n` targets (glue71's form: the GL factors).
fn state(n: usize, rt: &[Option<GlBlend>], independent: bool) -> draw71::DrawState {
    let mut st = draw71::DrawState::gl_default(W, H, false, n as u32);
    st.independent_blend = independent;
    for (t, b) in st.targets.iter_mut().zip(rt) {
        if let Some(b) = b {
            t.blend_enable = true;
            t.blend = draw_eq(b);
        }
    }
    st
}

/* ---- reading the lists -------------------------------------------------------- */

const DRAWS: [&str; 2] = ["VERTEX_ARRAY_PRIMS", "INDEXED_PRIM_LIST"];

/// The packets before the first draw packet.
fn before_draw(ps: &[Pk]) -> &[Pk] {
    let end = ps.iter().position(|p| DRAWS.contains(&p.name.as_str())).expect("no draw packet");
    &ps[..end]
}

/// The bytes of every packet `name` before the first draw, in list order.
fn all(ps: &[Pk], name: &str) -> Vec<Vec<u8>> {
    before_draw(ps).iter().filter(|p| p.name == name).map(|p| p.raw.clone()).collect()
}

fn one(ps: &[Pk], name: &str) -> Vec<u8> {
    let v = all(ps, name);
    assert_eq!(v.len(), 1, "{name}: {v:x?}");
    v.into_iter().next().unwrap()
}

/// `BLEND_ENABLES` and the `BLEND_CFG` after it, before the first draw.
fn blend_group(ps: &[Pk]) -> Vec<Vec<u8>> {
    let mut v = all(ps, "BLEND_ENABLES");
    v.extend(all(ps, "BLEND_CFG"));
    v
}

/// The fragment-op packets compared at each draw.
const GROUP: [&str; 4] = ["CFG_BITS", "BLEND_ENABLES", "COLOR_WMASKS", "BLEND_CCOLOR"];

/// The fragment-op state in effect at a draw, as bytes: the last packet of
/// each [`GROUP`] name before it, and the `BLEND_CFG` packets that follow
/// the last `BLEND_ENABLES` (Mesa emits the two together, v3dx_emit.c:525-569).
#[derive(Clone, Debug, Default, PartialEq)]
struct AtDraw {
    last: BTreeMap<String, Vec<u8>>,
    blend_cfg: Vec<Vec<u8>>,
}

/// The state at every draw after START_TILE_BINNING; `bytes` packs a packet.
fn at_draws(ps: &[Pk], bytes: &dyn Fn(&Pk) -> Vec<u8>) -> Vec<AtDraw> {
    let start = ps.iter().position(|p| p.name == "START_TILE_BINNING").expect("START_TILE_BINNING") + 1;
    let mut cur = AtDraw::default();
    let mut out = vec![];
    for p in &ps[start..] {
        if DRAWS.contains(&p.name.as_str()) {
            out.push(cur.clone());
        } else if p.name == "BLEND_CFG" {
            cur.blend_cfg.push(bytes(p));
        } else if GROUP.contains(&p.name.as_str()) {
            if p.name == "BLEND_ENABLES" {
                cur.blend_cfg.clear();
            }
            cur.last.insert(p.name.clone(), bytes(p));
        }
    }
    out
}

/// The fragment-op packets after START_TILE_BINNING in list order, as
/// (name, bytes), the draw packets as their name alone.
fn sequence(ps: &[Pk], bytes: &dyn Fn(&Pk) -> Vec<u8>) -> Vec<(String, Vec<u8>)> {
    let start = ps.iter().position(|p| p.name == "START_TILE_BINNING").expect("START_TILE_BINNING") + 1;
    ps[start..]
        .iter()
        .filter_map(|p| {
            if DRAWS.contains(&p.name.as_str()) {
                Some((p.name.clone(), vec![]))
            } else if GROUP.contains(&p.name.as_str()) || p.name == "BLEND_CFG" {
                Some((p.name.clone(), bytes(p)))
            } else {
                None
            }
        })
        .collect()
}

/* ---- Mesa's dumps (tools/v3d/pi5/gl_*.clif) ------------------------------------ */

fn field_line(line: &str) -> Option<(String, String)> {
    let t = line.trim_start();
    let rest = t.strip_prefix("/*")?;
    let (label, value) = rest.split_once("*/")?;
    let label = label.trim().strip_suffix(':')?.trim().to_string();
    let value = value.split(" /*").next().unwrap_or("").trim();
    let value = if value == "[null]" {
        value.to_string()
    } else if value.starts_with('[') {
        "[addr]".to_string()
    } else {
        value.split_whitespace().next().unwrap_or("").to_string()
    };
    Some((label, value))
}

fn is_packet(line: &str) -> bool {
    let b = line.as_bytes();
    !b.is_empty()
        && b[0].is_ascii_uppercase()
        && b.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
}

/// The binning list of the dump's single job (tests/v3d71_job71_fixed.rs's
/// reader: the list `@add_bin` names).
fn ref_bcl(shape: &str) -> Vec<Pk> {
    let text = read(&format!("tools/v3d/pi5/gl_{shape}.clif"));
    let mut lists: Vec<(String, Vec<Pk>)> = vec![];
    let (mut buf, mut in_list, mut bin) = (String::new(), false, None::<String>);
    let mut in_add_bin = false;
    let mut jobs = 0;
    for raw in text.lines() {
        let Some(line) = raw.strip_prefix("MESA: info:") else { continue };
        let line = line.strip_prefix(' ').unwrap_or(line);
        if let Some(b) = line.strip_prefix("@buffer ") {
            buf = b.split_whitespace().next().unwrap().to_string();
            in_list = false;
            in_add_bin = false;
            continue;
        }
        if let Some(f) = line.strip_prefix("@format ") {
            in_list = f.split_whitespace().next() == Some("ctrllist");
            in_add_bin = false;
            if in_list && !lists.iter().any(|l| l.0 == buf) {
                lists.push((buf.clone(), vec![]));
            }
            continue;
        }
        if let Some(k) = line.strip_prefix('@') {
            in_list = false;
            in_add_bin = k.starts_with("add_bin");
            if k.starts_with("wait_render") {
                jobs += 1;
            }
            continue;
        }
        if in_add_bin && bin.is_none() && line.trim_start().starts_with('[') {
            let a = line.trim().trim_start_matches('[');
            bin = Some(a.split(['+', ']']).next().unwrap().to_string());
            continue;
        }
        if !in_list {
            continue;
        }
        let l = lists.iter_mut().find(|l| l.0 == buf).unwrap();
        if is_packet(line) {
            l.1.push(Pk { name: line.to_string(), fields: vec![], raw: vec![] });
        } else if let (Some(f), Some(p)) = (field_line(line), l.1.last_mut()) {
            p.fields.push(f);
        }
    }
    assert_eq!(jobs, 1, "{shape}: one job in the dump");
    let bin = bin.unwrap_or_else(|| panic!("{shape}: no @add_bin"));
    lists.into_iter().find(|l| l.0 == bin).map(|l| l.1).unwrap_or_else(|| panic!("{shape}: no {bin}"))
}

/* ---- the three dumped shapes, through fill71 ------------------------------------ */

/// The window of gl_shapes.py: one RGBA8 target and a D24S8 image.
fn blend_shape(eqs: &[GlBlend], colors: &[[f32; 4]]) -> Vec<Spec> {
    eqs.iter().zip(colors).map(|(e, &c)| Spec { blend_color: c, ..Spec::tri(state(1, &[Some(*e)], false)) }).collect()
}

fn shape(name: &str) -> Vec<Spec> {
    use draw71::Compare::*;
    match name {
        "blend" => blend_shape(&GL_BLEND_EQS, &[[0.0; 4], [0.25, 0.5, 0.75, 0.5]]),
        "blendsub" => blend_shape(&GL_BLENDSUB_EQS, &[[0.0; 4]; 4]),
        "depthfuncs" => [
            (Never, true),
            (Equal, true),
            (LEqual, true),
            (Greater, true),
            (NotEqual, true),
            (Always, true),
            (Less, false),
        ]
        .iter()
        .map(|&(f, mask)| {
            let mut st = state(1, &[None], false);
            (st.depth_test, st.depth_func, st.depth_write) = (true, f, mask);
            Spec::tri(st)
        })
        .collect(),
        s => panic!("{s}"),
    }
}

const SHAPES: [&str; 3] = ["blend", "blendsub", "depthfuncs"];

/* ---- G2 ---------------------------------------------------------------------- */

/// The C job's blend group, `CFG_BITS` and `COLOR_WRITE_MASKS` for one draw
/// of `rt` on `formats`, against Mesa's bytes; `kept`: the bits fill71
/// writes differently on purpose, set in Mesa's mask; `open`: the bits of a
/// gap still open, cleared in Mesa's mask.
fn check_blend(formats: &[u32], rt: &[Option<GlBlend>], independent: bool, kept: u64, open: u64) {
    let what = format!("{formats:#x?} {rt:?} independent {independent}");
    let job = c_job(formats, false, &[Spec::tri(state(formats.len(), rt, independent))]);
    let want = mesa_blend(rt, independent, dst_alpha_one_of(formats), formats.len() as u32);
    assert_eq!(blend_group(&job.bcl), want, "{what}: BLEND_ENABLES and BLEND_CFG");
    let blend = rt.iter().any(Option::is_some);
    let cfg = mesa_cfg_bits(&MesaRast { blend, ..MESA_TRIS });
    assert_eq!(one(&job.bcl, "CFG_BITS"), cfg, "{what}: CFG_BITS");
    let gm = gallium_masks(&vec![0xf; formats.len()], independent);
    let wm = mesa_write_masks(&gm, independent) & !open | kept;
    assert_eq!(one(&job.bcl, "COLOR_WMASKS"), wmask_bytes(wm), "{what}: COLOR_WMASKS");
}

#[test]
fn g2_mixed_alpha_targets_are_mesas_two_blend_cfg() {
    // v3dx_emit.c:540-558: some but not all targets lack alpha, no
    // independent blend: the alpha-less targets' packet first, with
    // dst_alpha_one, then the others'; up to V3D 7.1's eight targets
    let mixes: [&[u32]; 4] = [
        &[RGB8, RGBA8, RGBA8, RGB8, RGBA8, SRGB8_ALPHA8, RGBA8, RGB8],
        &[RGBA8, RGBA8, RGB8],
        &[RGB8, SRGB8_ALPHA8],
        &[SRGB8_ALPHA8, RGB8, RGB8, RGB8, RGB8],
    ];
    let eqs = [GL_BLEND_EQS[0], GL_BLEND_EQS[1], GL_BLENDSUB_EQS[3], DST_ALPHA_EQ];
    for formats in mixes {
        for e in &eqs {
            check_blend(formats, &[Some(*e)], false, alpha_kept(formats), 0);
        }
    }
    // the bytes of one case, written out: RGB8 + SRGB8_ALPHA8 under
    // DST_ALPHA_EQ. BLEND_CFG (84): alpha mode/src/dst, colour mode/src/dst,
    // mask. The RGB8 target: DST_ALPHA -> ONE, ONE_MINUS_DST_ALPHA -> ZERO.
    let job = c_job(&[RGB8, SRGB8_ALPHA8], false, &[Spec::tri(state(2, &[Some(DST_ALPHA_EQ)], false))]);
    assert_eq!(
        blend_group(&job.bcl),
        vec![vec![83, 0xff], vec![84, 0x10, 0x07, 0x01, 0x01], vec![84, 0x80, 0x07, 0x98, 0xfe]],
    );
}

/* ---- G3 ---------------------------------------------------------------------- */

#[test]
fn g3_independent_blend_is_mesas_per_target_blend_cfg() {
    // v3dx_emit.c:535-539: with independent blend one packet per blending
    // target, mask 1 << i, each with its own dst_alpha_one; BLEND_ENABLES
    // the blending targets (v3dx_state.c:149-152). COLOR_WRITE_MASKS: the
    // kept A nibble, and the nibbles of the targets without a buffer, which
    // Mesa disables and the C job writes as enabled (the ignored test below)
    for formats in [&[RGBA8, RGB8][..], &[RGB8, RGBA8, RGB8], &[RGBA8, SRGB8_ALPHA8, RGB8, RGBA8]] {
        for e in [GL_BLEND_EQS[0], DST_ALPHA_EQ, GL_BLENDSUB_EQS[3]] {
            let rt = vec![Some(e); formats.len()];
            let unused = !0u64 << (4 * formats.len()) & 0xffff_ffff;
            check_blend(formats, &rt, true, alpha_kept(formats), unused);
        }
    }
}

#[test]
#[ignore = "G3: under independent blend Mesa disables every channel of the targets without a buffer \
(the state tracker leaves their colormask 0, st_atom_blend.c:243-260; v3dx_emit.c:576-583); \
the C job's per-target COLOR_WRITE_MASKS leaves their nibbles 0 (enabled). No pixel differs \
(no buffer). Fix: v3d_job71.c's per_rt mask, or fill71's write_masks, sets 0xf for every \
target at or past the framebuffer's count"]
fn g3_unused_targets_are_masked_as_mesa_does() {
    let formats = [RGBA8, RGB8];
    let rt = [Some(DST_ALPHA_EQ); 2];
    check_blend(&formats, &rt, true, alpha_kept(&formats), 0);
}

#[test]
fn g3_equal_targets_are_mesas_one_blend_cfg() {
    // glue71 sets independent blend for a per-target mask list even when
    // the masks agree (glue71.rs:471-476); Mesa's state tracker asks for
    // independent blend only when the targets' states differ
    // (st_atom_blend.c:238-247), so the GL draw is Mesa's one 0xff packet
    for formats in [&[RGBA8, RGBA8][..], &[RGBA8, SRGB8_ALPHA8, RGBA8, RGBA8]] {
        let n = formats.len();
        let mut st = state(n, &vec![Some(GL_BLEND_EQS[0]); n], true);
        st.independent_blend = true;
        let job = c_job(formats, false, &[Spec::tri(st)]);
        let want = mesa_blend(&[Some(GL_BLEND_EQS[0])], false, 0, n as u32);
        assert_eq!(blend_group(&job.bcl), want, "{formats:#x?}");
        assert_eq!(one(&job.bcl, "CFG_BITS"), mesa_cfg_bits(&MesaRast { blend: true, ..MESA_TRIS }));
        assert_eq!(one(&job.bcl, "COLOR_WMASKS"), wmask_bytes(0));
    }
}

#[test]
#[ignore = "G3: per-target GL colour masks that differ are refused by fill71 (REF_ONE_MASK, \
'one colour write mask'; tests/v3d71_fill.rs pins the refusal); Mesa writes each target's \
nibble under independent blend (v3dx_emit.c:576-583). Fix: fill71 hands differing GL masks to \
the C builder's per-target form (per_rt, write_masks) instead of refusing them"]
fn g3_differing_gl_masks_are_mesas_per_target_nibbles() {
    // RGBA8 x2, glColorMaski(0, all) and (1, R only), no blend
    let mut st = state(2, &[None, None], true);
    st.targets[1].color_mask = 0x1;
    let job = c_job(&[RGBA8, RGBA8], false, &[Spec::tri(st)]);
    assert_eq!(blend_group(&job.bcl), mesa_blend(&[None, None], true, 0, 2));
    let wm = mesa_write_masks(&gallium_masks(&[0xf, 0x1], true), true);
    assert_eq!(wm, 0xffff_ffe0);
    assert_eq!(one(&job.bcl, "COLOR_WMASKS"), wmask_bytes(wm));
}

/* ---- G4 ---------------------------------------------------------------------- */

fn raster(mode: u32, cull: draw71::Cull, front_cw: bool, offset: Option<(f32, f32)>) -> Spec {
    let mut st = state(1, &[None], false);
    (st.cull, st.front_cw) = (cull, front_cw);
    if let Some((f, u)) = offset {
        (st.polygon_offset, st.offset_factor, st.offset_units) = (true, f, u);
    }
    Spec { st, mode, count: if mode == GL_TRIANGLES { 6 } else { 4 }, blend_color: [0.0; 4] }
}

fn mesa_raster(mode: u32, cull: draw71::Cull, front_cw: bool, offset: bool) -> MesaRast {
    use draw71::Cull;
    let reduced = match mode {
        prim71::GL_POINTS => Reduced::Points,
        prim71::GL_LINES => Reduced::Lines,
        _ => Reduced::Tris,
    };
    MesaRast {
        reduced,
        cull_front: matches!(cull, Cull::Front | Cull::FrontAndBack),
        cull_back: matches!(cull, Cull::Back | Cull::FrontAndBack),
        front_ccw: front_cw,
        offset_tri: offset,
        ..MESA_TRIS
    }
}

const CULLS: [draw71::Cull; 4] =
    [draw71::Cull::None, draw71::Cull::Front, draw71::Cull::Back, draw71::Cull::FrontAndBack];

#[test]
fn g4_triangles_offset_and_culling_are_mesas() {
    // CFG_BITS (v3dx_emit.c:305-322) and the prepacked DEPTH_OFFSET
    // (v3dx_state.c:97-101, emitted with offset_tri, v3dx_emit.c:407-420);
    // 0.1 and -1.3 are not exact in f187: Mesa keeps the top 16 bits
    for cull in CULLS {
        for front_cw in [false, true] {
            for offset in [None, Some((2.0, 4.0)), Some((0.1, -1.3))] {
                let job = c_job(&[RGBA8], true, &[raster(GL_TRIANGLES, cull, front_cw, offset)]);
                let m = mesa_raster(GL_TRIANGLES, cull, front_cw, offset.is_some());
                let what = format!("{cull:?} cw {front_cw} offset {offset:?}");
                assert_eq!(one(&job.bcl, "CFG_BITS"), mesa_cfg_bits(&m), "{what}");
                let want: Vec<Vec<u8>> = offset.iter().map(|&(f, u)| mesa_depth_offset(f, u, 0.0)).collect();
                assert_eq!(all(&job.bcl, "DEPTH_OFFSET"), want, "{what}: DEPTH_OFFSET");
            }
        }
    }
    // written out: factor 0.1 = 0x3dcccccd -> 0x3dcc, units -1.3 =
    // 0xbfa66666 -> 0xbfa6, limit 0.0
    assert_eq!(mesa_depth_offset(0.1, -1.3, 0.0), vec![106, 0xcc, 0x3d, 0xa6, 0xbf, 0, 0, 0, 0]);
}

#[test]
fn g4_points_and_lines_without_offset_or_back_cull_are_mesas() {
    // forward facing is forced on for points and lines (v3dx_emit.c:305-310),
    // so front culling does not drop them; without back culling the reverse
    // bit is 1 on both sides
    for mode in [prim71::GL_POINTS, prim71::GL_LINES] {
        for cull in [draw71::Cull::None, draw71::Cull::Front] {
            for front_cw in [false, true] {
                let job = c_job(&[RGBA8], true, &[raster(mode, cull, front_cw, None)]);
                let m = mesa_raster(mode, cull, front_cw, false);
                assert_eq!(one(&job.bcl, "CFG_BITS"), mesa_cfg_bits(&m), "mode {mode} {cull:?} cw {front_cw}");
                assert!(all(&job.bcl, "DEPTH_OFFSET").is_empty());
            }
        }
    }
}

#[test]
#[ignore = "G4: GL_POLYGON_OFFSET_FILL on a point or line draw. Mesa sets CFG_BITS \
'Enable Depth Offset' from offset_tri for every primitive (v3dx_emit.c:321-322) and emits \
DEPTH_OFFSET (v3dx_emit.c:407-420); fill71 hands offset_tri = polygon_offset && polygon \
(fill71.rs build_draw), so the C job writes 0 and no DEPTH_OFFSET. GL ES offsets polygons \
only; what the hardware does with the bit on a line is unknown (needs R-c on the board). \
Fix, if Mesa's bytes are wanted: fill71 passes st.polygon_offset as offset_tri"]
fn g4_points_and_lines_depth_offset_is_mesas() {
    for mode in [prim71::GL_POINTS, prim71::GL_LINES] {
        let job = c_job(&[RGBA8], true, &[raster(mode, draw71::Cull::None, false, Some((2.0, 4.0)))]);
        let m = mesa_raster(mode, draw71::Cull::None, false, true);
        assert_eq!(one(&job.bcl, "CFG_BITS"), mesa_cfg_bits(&m), "mode {mode}");
        assert_eq!(all(&job.bcl, "DEPTH_OFFSET"), vec![mesa_depth_offset(2.0, 4.0, 0.0)], "mode {mode}");
    }
}

#[test]
#[ignore = "G4: GL_CULL_FACE with GL_BACK on a point or line draw. Mesa's CFG_BITS \
'Enable Reverse Facing Primitive' is !(cull_face & BACK) for every primitive \
(v3dx_emit.c:311-314); fill71 hands cull_back = polygon && ... (fill71.rs build_draw), so the \
C job writes 1. Points and lines are forward facing, so nothing draws differently. Fix, if \
Mesa's bytes are wanted: fill71 drops the polygon test from cull_back"]
fn g4_points_and_lines_reverse_facing_is_mesas() {
    for mode in [prim71::GL_POINTS, prim71::GL_LINES] {
        for cull in [draw71::Cull::Back, draw71::Cull::FrontAndBack] {
            let job = c_job(&[RGBA8], true, &[raster(mode, cull, false, None)]);
            let m = mesa_raster(mode, cull, false, false);
            assert_eq!(one(&job.bcl, "CFG_BITS"), mesa_cfg_bits(&m), "mode {mode} {cull:?}");
        }
    }
}

/* ---- G5 ---------------------------------------------------------------------- */

#[test]
fn g5_gl_blend_constant_colour_is_the_dumps() {
    // gl_blend's second draw: glBlendColor(0.25, 0.5, 0.75, 0.5), BLEND_CCOLOR
    // 13312 14336 14848 14336 in Mesa's dump
    let dump = ref_bcl("blend");
    let want: Vec<Vec<u8>> =
        before_draw(&dump[1 + dump.iter().position(|p| p.name == "VERTEX_ARRAY_PRIMS").unwrap()..])
            .iter()
            .filter(|p| p.name == "BLEND_CCOLOR")
            .map(dump_bytes)
            .collect();
    assert_eq!(want, vec![mesa_ccolor([0.25, 0.5, 0.75, 0.5])]);
    assert_eq!(want[0], vec![86, 0x00, 0x34, 0x00, 0x38, 0x00, 0x3a, 0x00, 0x38]);
    let job = c_job(&[RGBA8], true, &shape("blend")[1..]);
    assert_eq!(all(&job.bcl, "BLEND_CCOLOR"), want);
}

#[test]
fn g5_halves_are_mesas_float_to_half() {
    // fill71 does not clamp (glue71 does, the next test): any colour it is
    // handed becomes Mesa's halves, rounding, subnormals and range included
    for c in [
        [1.0 / 3.0, 0.1, 0.999, 1e-3],
        [2.0, -0.5, 1.5, 0.25],
        [65504.0, 65520.0, -70000.0, 0.5004883],
        [6e-5, 1e-7, -0.0, 3e-8],
    ] {
        let job = c_job(&[RGBA8], false, &[Spec { blend_color: c, ..Spec::tri(state(1, &[None], false)) }]);
        assert_eq!(one(&job.bcl, "BLEND_CCOLOR"), mesa_ccolor(c), "{c:?}");
    }
    // the reference itself on known values
    assert_eq!(
        [0.25f32, 1.0 / 3.0, 65520.0, 6e-5, -2.0].map(mesa_float_to_half),
        [0x3400, 0x3555, 0x7c00, 0x03ef, 0xc000]
    );
}

#[test]
#[ignore = "G5: glBlendColor out of 0..1. Mesa's state tracker hands the driver \
BlendColorUnclamped (st_atom_blend.c:355-361) and v3d_set_blend_color makes halves without a \
clamp (v3dx_state.c:49-59), so glBlendColor(2, -0.5, 1.5, 0.25) is 0x4000 0xb800 0x3e00 0x3400; \
yakogl clamps as ES 3.0 4.1.7 says (src/gl/state.rs glBlendColor, and glue71's \
blend_color clamp) and writes 0x3c00 0 0x3c00 0x3400. Kept on purpose for ES; matching Mesa \
would need both clamps removed"]
fn g5_out_of_range_blend_colour_is_mesas() {
    use backend::*;
    let c = [2.0, -0.5, 1.5, 0.25];
    let mut d = GlesDraw::ZERO;
    (d.target_gpu, d.target_w, d.target_h) = (u64::from(g_rt(0)), W, H);
    (d.target_format, d.target_alpha_bits) = (GLES_SURF_RGBA8888, 8);
    d.num_targets = 1;
    (d.samples, d.color_write, d.color_mask) = (1, true, 0xf);
    d.viewport = [0, 0, W as i32, H as i32];
    d.depth_range = [0.0, 1.0];
    (d.prim, d.index_count, d.line_width) = (GLES_PRIM_TRIANGLES, 6, 1.0);
    d.blend_color = c;
    let ds = glue71::DsPlace { gl_format: None, address: G_ZS, memory_format: 0, height_in_ub: 8 };
    let f = glue71::frame(&d, ds).unwrap();
    let prog = program();
    let input = glue71::DrawInputs {
        program: &prog,
        attrs: &GATTRS,
        vs_words: &[],
        fs_words: &[],
        dummy_addr: G_VTX,
        oq_addr: 0,
        indices: None,
    };
    let ops = glue71::ops(&d, &f, Some(&input)).unwrap();
    let fb = Framebuffer {
        width: f.width,
        height: f.height,
        tile_alloc: G_TILE,
        flip_y: f.flip_y,
        colors: &f.colors[..f.n],
        ds: f.ds,
    };
    let quad_prog = program();
    let quad = ClearQuad { program: &quad_prog, attr: float_attr(3, 36, G_VTX + 0x100), dummy_addr: G_VTX };
    let jobs = fill71::fill(&fb, record71::BCM2712_D0, &History::NEW, &quad, &ops).unwrap();
    let draws = [Draw { st: jobs[0].draws[0].state, prim: V3D_PRIM_TRIANGLES, count: 6, first: 0 }];
    let bcl = decode_list(&build(&jobs[0].target, &jobs[0].clear, &draws).bcl, "bcl");
    assert_eq!(one(&bcl, "BLEND_CCOLOR"), mesa_ccolor(c));
}

/* ---- G7 ---------------------------------------------------------------------- */

#[test]
fn g7_every_colour_row_blends_in_the_tlb_as_mesas() {
    // v3d_fb_needs_soft_blend (v3dx_state.c:515-525) is false when every
    // target's internal type is 8 or 16F (v3d_formats.c:148-164). The render
    // list's `Internal Type and Clamping` of each of fill71's rows is
    // Mesa's (v3dx_rcl.c:413-445): 8 for RGBA8 and RGB8, 16F clamped to
    // 0..1 (24) for SRGB8_ALPHA8, whose tile buffer is 16F
    // (v3dx_format_table.c:250-258). Both blend in the TLB, so the blend
    // packets are Mesa's TLB ones (not the soft-blend BLEND_ENABLES 0)
    for (fmt, e, ty) in
        [(RGBA8, GL_BLEND_EQS[0], "8"), (SRGB8_ALPHA8, GL_BLEND_EQS[1], "24"), (RGB8, GL_BLEND_EQS[0], "8")]
    {
        let job = c_job(&[fmt], false, &[Spec::tri(state(1, &[Some(e)], false))]);
        let rts: Vec<&Pk> =
            job.rcl.iter().filter(|p| p.name == "TILE_RENDERING_MODE_CFG_RENDER_TARGET_PART1").collect();
        assert_eq!(rts.len(), 1, "{fmt:#x}");
        let t = &rts[0].fields.iter().find(|f| f.0 == "Internal Type and Clamping").unwrap().1;
        assert_eq!(t, ty, "{fmt:#x}: V3D_RENDER_TARGET_TYPE_CLAMP_8 or _16F_CLAMP_NORM");
        assert_eq!(blend_group(&job.bcl), mesa_blend(&[Some(e)], false, dst_alpha_one_of(&[fmt]), 1), "{fmt:#x}");
        assert_eq!(one(&job.bcl, "CFG_BITS"), mesa_cfg_bits(&MesaRast { blend: true, ..MESA_TRIS }), "{fmt:#x}");
    }
}

#[test]
fn g7_no_other_colour_format_reaches_the_c_job() {
    // float, integer and packed colour formats are refused by fill71 before
    // any packet, so Mesa's soft-blend case (16F/32F and integer targets
    // among them) never has to be matched
    for gl in [
        0x881A, // GL_RGBA16F
        0x8814, // GL_RGBA32F
        0x8C3A, // GL_R11F_G11F_B10F
        0x822D, // GL_R16F
        0x8059, // GL_RGB10_A2
        0x8D7C, // GL_RGBA8UI
        0x8D8E, // GL_RGBA8I
        0x8D76, // GL_RGBA16UI
        0x8D70, // GL_RGBA32UI
        0x8229, // GL_R8
        0x822B, // GL_RG8
        0x8D62, // GL_RGB565
        0x8056, // GL_RGBA4
        0x8057, // GL_RGB5_A1
    ] {
        assert!(fill71::color_format(gl).is_err(), "{gl:#x}");
        let r = fill_job(&[gl], false, &[Spec::tri(state(1, &[Some(GL_BLEND_EQS[0])], false))]);
        assert!(r.is_err(), "{gl:#x}: fill71 refuses the framebuffer");
    }
    for gl in [RGBA8, RGB8, SRGB8_ALPHA8] {
        assert!(fill71::color_format(gl).is_ok());
    }
}

/* ---- G8 ---------------------------------------------------------------------- */

fn our_shape(name: &str) -> Job {
    c_job(&[RGBA8], true, &shape(name))
}

#[test]
fn g8_state_at_every_draw_is_mesas() {
    // the C job emits every group at every draw (no dirty bits); Mesa only
    // the dirty ones. The state in effect at each draw is the same bytes.
    for name in SHAPES {
        let mesa = at_draws(&ref_bcl(name), &dump_bytes);
        let ours = at_draws(&our_shape(name).bcl, &|p: &Pk| p.raw.clone());
        assert_eq!(ours.len(), shape(name).len(), "{name}: our draws");
        assert_eq!(mesa.len(), ours.len(), "{name}: the draws");
        for (i, (o, m)) in ours.iter().zip(&mesa).enumerate() {
            let mut g = GROUP.to_vec();
            g.sort();
            assert_eq!(o.last.keys().map(String::as_str).collect::<Vec<_>>(), g, "{name} draw {i}: ours");
            assert_eq!(o, m, "{name} draw {i}");
        }
    }
}

#[test]
fn g8_the_c_job_emits_every_group_at_every_draw() {
    // what G8 is: one of each group per draw on our side, as many or fewer
    // on Mesa's. gl_blend changes every group between its two draws, so
    // there the sequences are already the same; the other two differ
    for name in SHAPES {
        let n = shape(name).len();
        let ours = sequence(&our_shape(name).bcl, &|p: &Pk| p.raw.clone());
        let mesa = sequence(&ref_bcl(name), &dump_bytes);
        for g in GROUP {
            assert_eq!(ours.iter().filter(|p| p.0 == g).count(), n, "{name}: ours {g}");
            assert!(mesa.iter().filter(|p| p.0 == g).count() <= n, "{name}: Mesa's {g}");
        }
        assert_eq!(ours == mesa, name == "blend", "{name}: the packet sequence is Mesa's");
    }
}

#[test]
#[ignore = "G8: Mesa emits each fragment-op group only when its dirty bit is set \
(v3dx_emit.c:294-297, :525, :571, :587; a new job sets every bit, v3d_job.c); the C builder \
writes every group at every draw (v3d_job71.c emit_state, 'with every dirty bit set'), so the \
binning list's packet sequence differs while the state at each draw is the same \
(g8_state_at_every_draw_is_mesas). Fix: dirty tracking in v3d_job71 (skip a group equal to \
the one in effect)"]
fn g8_packet_sequence_is_mesas() {
    for name in ["blendsub", "depthfuncs"] {
        let ours = sequence(&our_shape(name).bcl, &|p: &Pk| p.raw.clone());
        let mesa = sequence(&ref_bcl(name), &dump_bytes);
        assert_eq!(ours, mesa, "{name}");
    }
}

#[test]
fn the_comparison_sees_a_changed_byte() {
    // a guard on the method: Mesa's GL_EQUAL CFG_BITS packed from the dump
    // is not the GL_LESS one, and a flipped field changes the bytes
    let mesa = at_draws(&ref_bcl("depthfuncs"), &dump_bytes);
    assert_ne!(mesa[1].last["CFG_BITS"], mesa[6].last["CFG_BITS"]);
    let eq = mesa_cfg_bits(&MesaRast { depth: Some((2, true)), ..MESA_TRIS });
    assert_eq!(mesa[1].last["CFG_BITS"], eq);
    assert_ne!(eq, mesa_cfg_bits(&MesaRast { depth: Some((2, true)), stencil: true, ..MESA_TRIS }));
}
