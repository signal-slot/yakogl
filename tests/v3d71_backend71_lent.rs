// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `src/v3d/backend71.rs`'s lent form (docs/notes/v3d71-nostd.md section 4,
//! item N6): `assemble_view` over the jobs `fill71::fill_each` hands its
//! sink, in storage the caller lends (`Lent71`: a stream pool, plan slots,
//! layout slots) through a `LentBuilder71`, writes the same bytes as the
//! owned host-test form (`fill71::fill`, `assemble_filled`, `Builder71`) on
//! the jobs of gl_test cases 5, 66 and 102.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_backend71_lent
//! ```
//!
//! The shapes are tests/v3d71_backend71_cases.rs's (gl_test's GL calls, one
//! flush per glFinish), with our programs (tools/v3d/gltest-shaders71/
//! ours_color_uv.h and ours_clear.h); the buffers sit at fixed addresses
//! here, since nothing is compared with Mesa's clifs (that test does). The C
//! builder (driver/src/v3d/v3d_job71.c over v3d_frame.c at
//! `-DV3D_CL_VER=71`) runs in a child process, tests/v3d71_backend71_harness.c
//! unchanged, once per job and form. For every job the two forms must give
//! the same binning, render and indirect lists byte for byte, the same
//! layouts, tiling, tile list and allocation sizes, and the same predicted
//! streams, attribute records and record descriptions. The lent form's own
//! refusals (a pool or slots too small) are named and leave nothing built.
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table,report-es2
#![cfg(all(feature = "gpu-v3d", feature = "host-test"))]
#![allow(dead_code)]

#[path = "../src/v3d/admit71.rs"]
mod admit71;
#[path = "../src/v3d/attr71.rs"]
#[allow(clippy::if_same_then_else)]
mod attr71;
#[path = "../src/v3d/backend71.rs"]
mod backend71;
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
#[allow(clippy::eq_op)]
mod rt71;
#[path = "../src/v3d/uniform71.rs"]
mod uniform71;
#[path = "../src/v3d/zskeep71.rs"]
mod zskeep71;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use backend71::{Builder71, DrawLayout71, DrawPlan71, Draws71, Finish71, Lent71, LentBuilder71, LentPlan71, List71};
use fill71::{
    ClearQuad, ClearReq, ColorBuffer, DrawIn, DrawView, DsBuffer, FillEach, Framebuffer, History, Op, Program,
};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

fn num(s: &str) -> u64 {
    let s = s.trim().trim_end_matches(['u', 'U', 'l', 'L']);
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).unwrap_or_else(|e| panic!("{s}: {e}")),
        None => s.parse().unwrap_or_else(|e| panic!("{s}: {e}")),
    }
}

const SIZE: u32 = 64;
/// Our programs' code.
const CODE: u32 = 0x200000;
/// The window's depth/stencil renderbuffer (GL_DEPTH24_STENCIL8, kept).
const ZS: u32 = 0x2000000;
const GL_FLOAT: u32 = 0x1406;
const GL_TRIANGLES: u32 = 4;
const GL_RGBA8: u32 = 0x8058;

/// Where every job's buffers sit (the cases test takes Mesa's addresses;
/// nothing here is compared with Mesa).
const BCL: u32 = 0x0010_0000;
const RCL: u32 = 0x0011_0000;
const IND: u32 = 0x0012_0000;
const TILE_ALLOC: u32 = 0x0014_0000;
const RT: u32 = 0x0040_0000;
const VERTEX: u32 = 0x0018_0000;
const QUAD: u32 = 0x0019_0000;

fn table() -> backend71::Table71 {
    // HUB_IDENT1 and HUB_IDENT3 of the board (tools/v3d/pi5/README.md)
    backend71::init(0x0008_1117, 0x0002_0a10).expect("the Pi 5's identity")
}

// ---- our programs (tools/v3d/gltest-shaders71/ours_*.h, read as data) --------

const OURS_COLOR_UV: &str = include_str!("../tools/v3d/gltest-shaders71/ours_color_uv.h");
const OURS_CLEAR: &str = include_str!("../tools/v3d/gltest-shaders71/ours_clear.h");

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

/// One of our programs as fill71 takes it (tests/v3d71_backend71_cases.rs's
/// reading of the same headers), the uniform lists leaked to `'static`.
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

/// (gl_test's program, the clear quad's): ours_color_uv and ours_clear.
fn programs() -> &'static (Program<'static>, Program<'static>) {
    static P: OnceLock<(Program<'static>, Program<'static>)> = OnceLock::new();
    P.get_or_init(|| {
        (our_program(OURS_COLOR_UV, "ours71_color_uv", CODE), our_program(OURS_CLEAR, "ours71_clear", CODE + 0x300))
    })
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

// ---- the C builder in a child process ---------------------------------------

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
        // One directory per process: the gate may run this binary in
        // several rows at once, all with the same CARGO_TARGET_TMPDIR.
        let dir =
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("v3d71_backend71_lent-{}", std::process::id()));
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
    // SAFETY: as `raw`, for a slice of plain structs or words.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)).to_vec() }
}

const CL_SIZE: u32 = 0x4000;
const GPU: [u32; 3] = [BCL, RCL, IND];

fn li(l: List71) -> usize {
    match l {
        List71::Bcl => 0,
        List71::Rcl => 1,
        List71::Ind => 2,
    }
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

/// What one run of the harness gives.
struct Run {
    status: u32,
    at: usize,
    code: i32,
    tiling: ffi71::V3dTiling,
    layouts: Vec<DrawLayout71>,
    tile_list: (u32, u32),
    qms: u32,
    qts: u32,
    lists: [Vec<u8>; 3],
}

impl Run {
    fn error(&self) -> Option<backend71::BuildError71> {
        match self.status {
            0 => None,
            1 => Some(backend71::BuildError71::Begin),
            2 => Some(backend71::BuildError71::Draw { index: self.at, code: self.code }),
            _ => Some(backend71::BuildError71::End),
        }
    }
}

/// v3d_job71_begin, _draw for each draw, _end and _alloc_sizes in the
/// child process (tests/v3d71_backend71_cases.rs's protocol).
fn run_child(target: &ffi71::V3dJob71Target, draws: &[backend71::Draw71<'_>], clear: &ffi71::V3dJob71Clear) -> Run {
    let mut inp = vec![];
    let w = |v: &mut Vec<u8>, x: u32| v.extend(x.to_ne_bytes());
    w(&mut inp, 0x3731_4a42);
    w(&mut inp, draws.len() as u32);
    inp.extend(raw(target));
    inp.extend(raw(clear));
    for x in [GPU[0], GPU[1], GPU[2], CL_SIZE, backend71::PAGE_SIZE] {
        w(&mut inp, x);
    }
    for d in draws {
        inp.extend(raw(&d.st));
        inp.extend(raw(&d.fs));
        inp.extend(raw(&d.vs));
        inp.extend(raw(&d.cs));
        for x in [d.prim, d.count, d.first, d.vs_writes_psiz as u32] {
            w(&mut inp, x);
        }
        for n in [d.fs_uniforms.len(), d.vs_uniforms.len(), d.cs_uniforms.len(), d.fs_gl.len(), d.vs_gl.len()] {
            w(&mut inp, n as u32);
        }
        w(&mut inp, d.attrs.len() as u32);
        inp.extend(raw_slice(d.fs_uniforms));
        inp.extend(raw_slice(d.vs_uniforms));
        inp.extend(raw_slice(d.cs_uniforms));
        inp.extend(raw_slice(d.fs_gl));
        inp.extend(raw_slice(d.vs_gl));
        inp.extend(raw_slice(d.attrs));
    }
    let mut child = Command::new(harness()).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(&inp).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "harness exit {:?}", out.status.code());
    let mut r = Rd(&out.stdout);
    let status = r.u32();
    let at = r.u32() as usize;
    let code = r.u32() as i32;
    let tb: [u32; 8] = core::array::from_fn(|_| r.u32());
    let tiling = ffi71::V3dTiling {
        tile_w: tb[0],
        tile_h: tb[1],
        tiles_x: tb[2],
        tiles_y: tb[3],
        supertile_w: tb[4],
        supertile_h: tb[5],
        frame_w_supertiles: tb[6],
        frame_h_supertiles: tb[7],
    };
    let n = r.u32();
    let layouts = (0..n)
        .map(|_| DrawLayout71 {
            fs_uniforms: r.u32(),
            vs_uniforms: r.u32(),
            cs_uniforms: r.u32(),
            record: r.u32(),
            attr_records: r.u32(),
        })
        .collect();
    let (ls, le, qms, qts) = (r.u32(), r.u32(), r.u32(), r.u32());
    let mut lists: [Vec<u8>; 3] = Default::default();
    for l in &mut lists {
        let used = r.u32() as usize;
        *l = r.take(used).to_vec();
    }
    Run { status, at, code, tiling, layouts, tile_list: (ls, le), qms, qts, lists }
}

/// The owned form's builder: `Builder71` over the harness.
#[derive(Default)]
struct Owned {
    lists: [Vec<u8>; 3],
}

impl Builder71 for Owned {
    fn gpu(&self, l: List71) -> u32 {
        GPU[li(l)]
    }

    fn build(
        &mut self,
        target: &ffi71::V3dJob71Target,
        draws: &[backend71::Draw71<'_>],
        clear: &ffi71::V3dJob71Clear,
    ) -> Result<backend71::Built71, backend71::BuildError71> {
        let r = run_child(target, draws, clear);
        self.lists = r.lists.clone();
        if let Some(e) = r.error() {
            return Err(e);
        }
        Ok(backend71::Built71 {
            tiling: r.tiling,
            layouts: r.layouts,
            tile_list: r.tile_list,
            tile_alloc_size: r.qms,
            tile_state_size: r.qts,
        })
    }

    fn bytes(&self, l: List71) -> &[u8] {
        &self.lists[li(l)]
    }
}

/// The lent form's builder: `LentBuilder71` over the harness, the layouts
/// written into the caller's slots.
#[derive(Default)]
struct Lending {
    lists: [Vec<u8>; 3],
    /// The number of build_into calls.
    builds: usize,
}

impl LentBuilder71 for Lending {
    fn list_gpu(&self, l: List71) -> u32 {
        GPU[li(l)]
    }

    fn build_into(
        &mut self,
        target: &ffi71::V3dJob71Target,
        draws: Draws71<'_, '_>,
        clear: &ffi71::V3dJob71Clear,
        layouts: &mut [DrawLayout71],
    ) -> Result<Finish71, backend71::BuildError71> {
        self.builds += 1;
        let ds: Vec<backend71::Draw71<'_>> =
            (0..draws.len()).map(|i| draws.get(i).unwrap().expect("a draw backend71 admitted")).collect();
        let r = run_child(target, &ds, clear);
        self.lists = r.lists.clone();
        if let Some(e) = r.error() {
            return Err(e);
        }
        for (index, lo) in r.layouts.iter().enumerate() {
            let slot =
                layouts.get_mut(index).ok_or(backend71::BuildError71::Draw { index, code: ffi71::V3D_JOB71_FULL })?;
            *slot = *lo;
        }
        Ok(Finish71 {
            tiling: r.tiling,
            draws: r.layouts.len(),
            tile_list: r.tile_list,
            tile_alloc_size: r.qms,
            tile_state_size: r.qts,
        })
    }

    fn list_bytes(&self, l: List71) -> &[u8] {
        &self.lists[li(l)]
    }
}

// ---- the GL state model (tests/v3d71_backend71_cases.rs's, colour only) ------

/// gl_test's window: one GL_RGBA8 colour buffer and a kept
/// GL_DEPTH24_STENCIL8 renderbuffer.
struct Gl {
    st: draw71::DrawState,
    clear_color: [f32; 4],
    color_mask: u8,
    scissor: Option<[i32; 4]>,
    ops: Vec<Op<'static>>,
    /// Each glFinish's ops.
    flushes: Vec<Vec<Op<'static>>>,
}

impl Gl {
    fn new() -> Gl {
        let mut st = draw71::DrawState::gl_default(SIZE, SIZE, false, 1);
        st.viewport = [0.0, 0.0, SIZE as f32, SIZE as f32];
        Gl { st, clear_color: [0.0; 4], color_mask: 0xf, scissor: None, ops: vec![], flushes: vec![] }
    }

    fn mask(&mut self, m: u8) {
        self.color_mask = m;
        for t in &mut self.st.targets {
            t.color_mask = m;
        }
    }

    /// glClear(GL_COLOR_BUFFER_BIT).
    fn clear(&mut self) {
        self.ops.push(Op::Clear(ClearReq {
            color: Some(self.clear_color),
            draw_buffers: 1,
            color_mask: self.color_mask,
            depth: None,
            depth_mask: self.st.depth_write,
            stencil: None,
            stencil_mask: 0xff,
            scissor: self.scissor,
        }));
    }

    /// glDrawArrays(GL_TRIANGLES, 0, 6) with gl_test's program and its
    /// 40-byte vertex (pos4 +0, colour4 +16, uv2 +32).
    fn draw(&mut self) {
        let attrs: &'static [attr71::Attr] = Box::leak(Box::new([
            float_attr(4, 40, VERTEX),
            float_attr(4, 40, VERTEX + 16),
            float_attr(2, 40, VERTEX + 32),
        ]));
        let mut st = self.st;
        st.scissor = self.scissor;
        self.ops.push(Op::Draw(fill71::boxed(DrawIn {
            state: st,
            line_width: 1.0,
            blend_color: [0.0; 4],
            program: &programs().0,
            attrs,
            dummy_addr: VERTEX,
            prim: prim71::Draw::arrays(GL_TRIANGLES, 0, 6),
            vs_words: &[],
            fs_words: &[],
            oq_addr: 0,
        })));
    }

    fn finish(&mut self) {
        let ops = std::mem::take(&mut self.ops);
        self.flushes.push(ops);
    }
}

/// Case 5, `case_scissor`.
fn shape_scissor(g: &mut Gl) {
    g.clear_color = [0.0, 0.0, 0.0, 1.0];
    g.clear();
    g.finish();
    g.scissor = Some([0, 0, 32, 32]);
    g.clear();
    g.draw();
    g.finish();
}

/// Case 66, `case_clearvp`.
fn shape_viewport(g: &mut Gl) {
    g.clear_color = [1.0, 1.0, 1.0, 1.0];
    g.clear();
    g.finish();
    g.st.viewport = [0.0, 0.0, 32.0, 32.0];
    g.clear_color = [0.0, 0.0, 1.0, 1.0];
    g.clear();
    g.finish();
    g.st.viewport = [0.0, 0.0, 64.0, 64.0];
    g.scissor = Some([0, 0, 32, 32]);
    g.clear_color = [0.0, 1.0, 0.0, 1.0];
    g.clear();
    g.finish();
}

/// Case 102, `case_maskclear`.
fn shape_colormask(g: &mut Gl) {
    g.clear_color = [0.0, 0.0, 0.0, 1.0];
    g.clear();
    g.finish();
    g.mask(0b1001);
    g.clear_color = [1.0, 1.0, 1.0, 0.5];
    g.clear();
    g.finish();
    g.mask(0xf);
    g.clear_color = [0.0, 0.0, 0.0, 1.0];
    g.clear();
    g.finish();
    g.scissor = Some([0, 0, 32, 32]);
    g.mask(0b0010);
    g.clear_color = [0.0, 1.0, 0.0, 0.0];
    g.clear();
    g.finish();
    g.scissor = None;
    g.mask(0xf);
    g.clear_color = [0.0, 0.0, 0.0, 1.0];
    g.clear();
    g.finish();
    g.mask(0b0100);
    g.clear_color = [0.0, 0.0, 1.0, 0.0];
    g.clear();
    g.mask(0xf);
    g.draw();
    g.finish();
}

/// The op lists of a case's flushes, one per glFinish.
type Flushes = Vec<Vec<Op<'static>>>;

/// A gl_test case: its number, its shape's name and the shape's GL calls.
type Shape = (u32, &'static str, fn(&mut Gl));

const SHAPES: [Shape; 3] =
    [(5, "scissor", shape_scissor), (66, "viewport", shape_viewport), (102, "colormask", shape_colormask)];

/// (gl_test case, shape, its flushes' op lists).
fn cases() -> Vec<(u32, &'static str, Flushes)> {
    SHAPES
        .into_iter()
        .map(|(n, name, f)| {
            let mut g = Gl::new();
            f(&mut g);
            (n, name, g.flushes)
        })
        .collect()
}

fn colors() -> [ColorBuffer; 1] {
    [ColorBuffer {
        gl_format: GL_RGBA8,
        address: RT,
        memory_format: ffi71::V3D_MEMORY_FORMAT_UIF_NO_XOR,
        height_in_ub_or_stride: 8,
    }]
}

fn framebuffer(colors: &[ColorBuffer]) -> Framebuffer<'_> {
    let ds = Some(DsBuffer {
        gl_format: fill71::GL_DEPTH24_STENCIL8,
        address: ZS,
        memory_format: ffi71::V3D_MEMORY_FORMAT_UIF_NO_XOR,
        height_in_ub: 8,
        stencil_address: 0,
    });
    Framebuffer { width: SIZE, height: SIZE, tile_alloc: TILE_ALLOC, flip_y: false, colors, ds }
}

fn quad() -> ClearQuad<'static> {
    ClearQuad { program: &programs().1, attr: float_attr(4, 16, QUAD), dummy_addr: QUAD }
}

// ---- the two forms -------------------------------------------------------------

/// One assembled job, as either form gives it.
#[derive(Debug, PartialEq)]
struct Job {
    lists: [Vec<u8>; 3],
    admitted: admit71::FrameAdmitted,
    plans: Vec<DrawPlan71>,
    layouts: Vec<DrawLayout71>,
    tiling: ffi71::V3dTiling,
    tile_list: (u32, u32),
    tile_alloc_size: u32,
    tile_state_size: u32,
    /// Clear quads' vertices, as fill71 gives them.
    quads: Vec<Option<[[f32; 4]; 4]>>,
}

/// The owned form: fill71::fill, then assemble_filled on each job.
fn owned_form(ops: &[Op<'_>], hist: &History) -> (Vec<Job>, History) {
    let colors = colors();
    let fb = framebuffer(&colors);
    let jobs = fill71::fill(&fb, record71::BCM2712_D0, hist, &quad(), ops).expect("fill71 fills the flush");
    let after = jobs.last().map_or(*hist, |j| j.after);
    let out = jobs
        .iter()
        .map(|j| {
            let mut b = Owned::default();
            let a = backend71::assemble_filled(&table(), &fb, j, &mut b).unwrap_or_else(|e| panic!("owned: {e}"));
            Job {
                lists: b.lists.clone(),
                admitted: a.admitted,
                plans: a.draws,
                layouts: a.built.layouts,
                tiling: a.built.tiling,
                tile_list: a.built.tile_list,
                tile_alloc_size: a.built.tile_alloc_size,
                tile_state_size: a.built.tile_state_size,
                quads: j.draws.iter().map(|d| d.quad).collect(),
            }
        })
        .collect();
    (out, after)
}

/// Storage a caller lends: `slots` draws, `words` stream words.
struct Store {
    pool: Vec<u32>,
    plans: Vec<LentPlan71>,
    layouts: Vec<DrawLayout71>,
}

impl Store {
    fn new(slots: usize, words: usize) -> Store {
        Store {
            pool: vec![0xdead_beef; words],
            plans: vec![LentPlan71::empty(); slots],
            layouts: vec![DrawLayout71::default(); slots],
        }
    }
    fn lent(&mut self) -> Lent71<'_> {
        Lent71 { pool: &mut self.pool, plans: &mut self.plans, layouts: &mut self.layouts }
    }
}

/// The lent form: fill71::fill_each with a scratch of `slots` draws, and
/// assemble_view inside the sink in `store`.
fn lent_form(ops: &[Op<'_>], hist: &History, slots: usize, store: &mut Store) -> Result<(Vec<Job>, History), FillEach> {
    let colors = colors();
    let fb = framebuffer(&colors);
    let table = table();
    let quad = quad();
    let mut scratch = vec![DrawView::new(); slots];
    let mut jobs = vec![];
    let mut after = *hist;
    fill71::fill_each(&fb, record71::BCM2712_D0, hist, &quad, ops, &mut scratch, |view| {
        let mut b = Lending::default();
        let mut lent = store.lent();
        let j = backend71::assemble_view(&table, &fb, view, &mut b, &mut lent)?;
        let n = j.draws();
        assert_eq!(b.builds, 1, "one build a job");
        assert_eq!(n, view.draws.len());
        let words: usize = lent.plans[..n].iter().map(|p| p.streams.iter().map(|s| s.len).sum::<usize>()).sum();
        assert_eq!(j.words, words, "the pool words used are the streams'");
        jobs.push(Job {
            lists: b.lists.clone(),
            admitted: j.admitted,
            plans: lent.plans[..n].iter().map(|p| DrawPlan71::from_lent(p, &lent.pool[..j.words])).collect(),
            layouts: lent.layouts[..n].to_vec(),
            tiling: j.built.tiling,
            tile_list: j.built.tile_list,
            tile_alloc_size: j.built.tile_alloc_size,
            tile_state_size: j.built.tile_state_size,
            quads: view.draws.iter().map(|d| d.quad).collect(),
        });
        after = view.after;
        Ok(())
    })?;
    Ok((jobs, after))
}

#[test]
fn the_lent_form_writes_the_owned_forms_bytes_for_cases_5_66_102() {
    let mut drew = 0;
    for (case, shape, flushes) in cases() {
        let (mut ho, mut hl) = (History::NEW, History::NEW);
        for (f, ops) in flushes.iter().enumerate() {
            let (owned, ao) = owned_form(ops, &ho);
            // a pool and slots that just fit the largest job of these shapes
            let mut store = Store::new(4, 1024);
            let (lent, al) =
                lent_form(ops, &hl, 4, &mut store).unwrap_or_else(|e| panic!("case {case} flush {f}: {e:?}"));
            assert_eq!(owned.len(), lent.len(), "case {case} ({shape}) flush {f}: the job count");
            for (k, (o, l)) in owned.iter().zip(&lent).enumerate() {
                let w = format!("case {case} ({shape}) flush {f} job {k}");
                for (i, name) in ["binning list", "render list", "indirect buffer"].iter().enumerate() {
                    assert!(!o.lists[i].is_empty(), "{w}: the {name} is empty");
                    assert_eq!(o.lists[i], l.lists[i], "{w}: the {name}");
                }
                assert_eq!(o, l, "{w}");
                drew += o.plans.len();
            }
            assert_eq!(ao, al, "case {case} flush {f}: the history after");
            (ho, hl) = (ao, al);
        }
    }
    // case 5: the clear quad and the quad; 66: the clear quad; 102: the
    // clear quads of the R+A, G-only and B-only clears and the quad
    assert_eq!(drew, 2 + 1 + 4, "the draws of the three cases");
}

#[test]
fn the_lent_form_fills_the_pool_from_its_start_on_each_job() {
    let (_, _, flushes) = cases().into_iter().find(|c| c.0 == 5).unwrap();
    let ops = &flushes[1];
    let mut store = Store::new(2, 64);
    let (jobs, _) = lent_form(ops, &History::NEW, 2, &mut store).expect("case 5's second flush");
    assert_eq!(jobs.len(), 1);
    // the clear quad's streams start the pool, the quad's follow
    let s = &store.plans[..2];
    assert_eq!(s[0].streams[0].start, 0);
    let mut next = 0;
    for p in s {
        for sp in p.streams {
            assert_eq!(sp.start, next, "the streams are packed in draw and stage order");
            next += sp.len;
        }
    }
    assert!(next > 0 && next <= 64);
    assert!(store.pool[next..].iter().all(|&w| w == 0xdead_beef), "nothing past the streams is written");
}

#[test]
fn a_pool_too_small_is_backend71s_named_refusal() {
    let (_, _, flushes) = cases().into_iter().find(|c| c.0 == 5).unwrap();
    let ops = &flushes[1];
    let mut store = Store::new(2, 1);
    let e = lent_form(ops, &History::NEW, 2, &mut store).unwrap_err();
    let want = format!("backend71: {}", backend71::REF_STREAM_POOL);
    match e {
        FillEach::Refused(r) => assert_eq!(r.to_string(), want),
        other => panic!("{other:?}"),
    }
    assert!(backend71::LENT_REFUSALS.contains(&backend71::REF_STREAM_POOL));
}

#[test]
fn slots_too_few_are_backend71s_named_refusal_before_any_build() {
    let (_, _, flushes) = cases().into_iter().find(|c| c.0 == 5).unwrap();
    let ops = &flushes[1];
    let colors = colors();
    let fb = framebuffer(&colors);
    let table = table();
    let quad = quad();
    let mut scratch = vec![DrawView::new(); 2];
    let mut store = Store::new(1, 1024);
    let mut b = Lending::default();
    let r = fill71::fill_each(&fb, record71::BCM2712_D0, &History::NEW, &quad, ops, &mut scratch, |view| {
        backend71::assemble_view(&table, &fb, view, &mut b, &mut store.lent()).map(|_| ())
    });
    assert_eq!(
        r.unwrap_err(),
        FillEach::Refused(backend71::Refusal {
            module: "backend71",
            reason: admit71::reason(format_args!("{}", backend71::REF_LENT_DRAWS)),
        })
    );
    assert_eq!(b.builds, 0, "nothing is built for a job the slots cannot hold");
    assert!(backend71::LENT_REFUSALS.contains(&backend71::REF_LENT_DRAWS));
}

#[test]
fn plan_lent_leaves_the_pool_as_it_was_on_a_refusal() {
    let (_, _, flushes) = cases().into_iter().find(|c| c.0 == 5).unwrap();
    let Op::Draw(d) = &flushes[1][1] else { panic!("case 5's second flush draws second") };
    let colors = colors();
    let fb = framebuffer(&colors);
    let ops = [Op::Draw(d.clone())];
    let jobs = fill71::fill(&fb, record71::BCM2712_D0, &History::NEW, &quad(), &ops).unwrap();
    let fd = &jobs[0].draws[0];
    let good = backend71::draw_of(fd).unwrap();
    let mut words = vec![0u32; 256];
    let mut pool = backend71::StreamPool71::new(&mut words);
    let p = backend71::plan_lent(&table(), &good, IND, &mut pool).expect("gl_test's quad");
    let used = pool.used();
    assert_eq!(used, backend71::stream_words(&good));
    assert_eq!(DrawPlan71::from_lent(&p, pool.words()), backend71::plan_draw(&table(), &good, IND).unwrap());
    // a program reading the base instance is refused after its streams
    let mut vs = good.vs;
    vs.uses_biid = true;
    let bad = backend71::Draw71 { vs, ..good };
    let e = backend71::plan_lent(&table(), &bad, IND, &mut pool).unwrap_err();
    assert_eq!(e.module, "backend71");
    assert_eq!(pool.used(), used, "the refused draw's streams are taken back");
}

#[test]
fn a_view_draws_as_its_owned_copy() {
    let (_, _, flushes) = cases().into_iter().find(|c| c.0 == 102).unwrap();
    let ops = flushes.last().unwrap();
    let colors = colors();
    let fb = framebuffer(&colors);
    let owned = fill71::fill(&fb, record71::BCM2712_D0, &History::NEW, &quad(), ops).unwrap();
    let mut scratch = vec![DrawView::new(); 4];
    let mut k = 0;
    fill71::fill_each(&fb, record71::BCM2712_D0, &History::NEW, &quad(), ops, &mut scratch, |view| {
        for (v, fd) in view.draws.iter().zip(&owned[k].draws) {
            let a = backend71::draw_of_view(v).unwrap();
            let b = backend71::draw_of(fd).unwrap();
            assert_eq!(a.fs_uniforms, b.fs_uniforms);
            assert_eq!(a.vs_uniforms, b.vs_uniforms);
            assert_eq!(a.cs_uniforms, b.cs_uniforms);
            assert_eq!(a.fs_gl, b.fs_gl);
            assert_eq!(a.vs_gl, b.vs_gl);
            assert_eq!(a.attrs, b.attrs);
            assert_eq!(a.st, b.st);
            assert_eq!(
                (a.prim, a.count, a.first, a.instances, a.indices),
                (b.prim, b.count, b.first, b.instances, b.indices)
            );
            assert_eq!(a.vs_writes_psiz, b.vs_writes_psiz);
        }
        k += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(k, owned.len());
}
