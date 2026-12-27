// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 table records a draw whose arrays outgrow the job's data
//! arena (Pi 5 dEQP-GLES2 family tv-data-arena,
//! tools/cts/pi5-gles2-families/tv-data-arena.txt): `yakogl_backend_v3d71`
//! (src/v3d/table71.rs) driven through the GL core's entry points with
//! dEQP texture.vertex.2d's draw, and the job it submits read back.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d71,shaderc-online,no-shader-table --test v3d71_data_spill
//! ```
//!
//! # The draw (es2fVertexTextureTests.cpp)
//!
//! `GRID_SIZE_2D` is 127 (line 78): `PosTexCoordQuadGrid` (lines 313-353)
//! makes four vertices and six 16-bit indices a cell, and the case draws
//! them from client memory with one `glDrawElements` (lines 754-793): two
//! vec2 arrays of 127 x 127 x 4 vertices and 127 x 127 x 6 indices, the
//! sizes [`GRID_ARRAY`] and [`GRID_INDICES`]. No piece is larger than the
//! arena (`table71::DATA_BYTES`), the three together are, so the draw never
//! fitted an empty job and was refused ("the draw's arrays do not fit the
//! job's data arena", -ENOMEM). The cube grid (`GRID_SIZE_CUBE` 63, a vec2
//! and a vec3 array) is under the arena for each of its draws
//! ([`CUBE_DRAW`]); `six_cube_grids_stay_in_the_arena` holds that.
//!
//! # What is checked
//!
//! The first draw of a queue stages a piece the arena cannot take in GPU
//! memory of its own (`rec::stage`, the 4.2 table's `spill`). From the
//! submitted job alone: each attribute record's address and the
//! `INDEX_BUFFER_SETUP` address name the bytes the application passed; the
//! pieces outside the arena are allocations of their own, live when the job
//! is submitted and freed once it has run; a small draw stays in the arena;
//! a draw the queue has no room for is submitted after the queue, in order;
//! and with no GPU memory for a piece the draw is refused by name, what it
//! had staged is given back and the next draw is recorded.
//!
//! The OSAL is the mock of tests/v3d71_table_rig/mod.rs and the C builder
//! the real driver/src/v3d/v3d_job71.c, as in tests/v3d71_table_draw.rs.
//!
//! # One process a test
//!
//! The GL core stages client arrays in grow-only scratch that a static of
//! the draw path keeps (src/gl/draw.rs `DrawState::attrib_scratch`,
//! `index_scratch`), and the rig gives every test a new carve-out: a second
//! test of one process would stage into the first one's freed memory (the
//! library's own tests forget the scratch with `draw::reset_for_tests`,
//! which an integration test cannot reach). So each test runs its body in
//! a process of its own ([`alone`]).
//!
//! gate: test host-test,gpu-v3d71,shaderc-online,no-shader-table
#![cfg(all(feature = "gpu-v3d71", feature = "host-test", feature = "shaderc-online"))]
// Out of an ES 2.0 build: every test compiles a `#version 300 es` shader.
#![cfg(not(feature = "report-es2"))]

mod v3d71_table_rig;

use std::ffi::c_void;

use v3d71_table_rig::{all_allocs, gpu_block, kicks, log_lines, logs_with, rig, Kick, Rig, GPU_BASE, GPU_BYTES};
use yakogl::backend;
use yakogl::gl::buffer::*;
use yakogl::gl::consts::*;
use yakogl::gl::context::{gl_context_create, gl_context_destroy, GlContext};
use yakogl::gl::draw::*;
use yakogl::gl::program::*;
use yakogl::gl::shader::*;
use yakogl::gl::state::*;
use yakogl::gl::types::*;
use yakogl::gl::vertex::*;
use yakogl::v3d::table71::{self, DATA_BYTES, REFUSAL_PREFIX};
use yakogl::v3d::{attr71, record71};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// dEQP's `GRID_SIZE_2D`.
const GRID: usize = 127;
/// One vec2 array of the 2D grid, and its indices, in bytes.
const GRID_ARRAY: usize = GRID * GRID * 4 * 8;
const GRID_INDICES: usize = GRID * GRID * 6 * 2;
/// The measurement: no piece outgrows the arena, the draw does.
const _: () = assert!(GRID_ARRAY < DATA_BYTES && 2 * GRID_ARRAY + GRID_INDICES > DATA_BYTES);
/// dEQP's `GRID_SIZE_CUBE`, and one cube draw's bytes (vec2 positions,
/// vec3 coordinates, indices): under the arena.
const CUBE: usize = 63;
const CUBE_DRAW: usize = CUBE * CUBE * 4 * (8 + 12) + CUBE * CUBE * 6 * 2;
const _: () = assert!(CUBE_DRAW < DATA_BYTES);

/* ---- the packet table (tests/v3d71_table_indexed.rs) ---------------------------------- */

struct FieldDef {
    name: String,
    start: u32,
    size: u32,
    default: Option<u64>,
}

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

fn packet_defs() -> Vec<PacketDef> {
    let rel = "third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml";
    let xml = std::fs::read_to_string(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"));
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
                default: attr(line, "default").map(|v| v.parse().unwrap()),
            });
        }
    }
    defs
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

/// The packets of a list with their bodies (the bytes after the code).
fn walk<'d, 'b>(defs: &'d [PacketDef], bytes: &'b [u8]) -> Vec<(&'d PacketDef, &'b [u8])> {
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
                .unwrap_or_else(|| panic!("bcl byte {i}: no 7.1 packet of code {code} matches"))
        };
        assert!(i + def.len <= bytes.len(), "{} at byte {i} runs past the list", def.name);
        out.push((def, &bytes[i + 1..i + def.len]));
        i += def.len;
    }
    out
}

fn field(def: &PacketDef, body: &[u8], name: &str) -> u64 {
    let f = def.fields.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("{}.{name}", def.name));
    bits(body, f.start, f.size)
}

/// One draw of a submitted job: where its attribute records and its index
/// buffer setup point.
#[derive(Debug, Default)]
struct Seen {
    attrs: Vec<u32>,
    indices: Option<u32>,
}

/// The draws of a job's binning list, in order.
fn draws(k: &Kick) -> Vec<Seen> {
    let defs = packet_defs();
    let mut out = vec![];
    let mut cur = Seen::default();
    for (def, body) in walk(&defs, k.bcl()) {
        match def.name.as_str() {
            "GL_SHADER" => {
                /* the packet's address is in 32-byte units; the attribute
                 * records follow the 32-byte record */
                let at = (field(def, body, "address") as u32) << 5;
                let n = field(def, body, "number of attribute arrays") as usize;
                cur.attrs = (0..n)
                    .map(|i| {
                        let r = k.at(at + (record71::RECORD_SIZE + i * attr71::RECORD_BYTES) as u32, 4);
                        u32::from_le_bytes(r.try_into().unwrap())
                    })
                    .collect();
            }
            "INDEX_BUFFER_SETUP" => cur.indices = Some(field(def, body, "Address") as u32),
            "INDEXED_PRIM_LIST"
            | "INDEXED_INSTANCED_PRIM_LIST"
            | "VERTEX_ARRAY_PRIMS"
            | "VERTEX_ARRAY_INSTANCED_PRIMS"
            | "VERTEX_ARRAY_SINGLE_INSTANCE_PRIMS" => out.push(core::mem::take(&mut cur)),
            _ => {}
        }
    }
    out
}

/* ---- the GL side ---------------------------------------------------------------------- */

const W: GLsizei = 64;

/// The rig's OSAL and table, the table initialised, and a context with a
/// 64x64 window surface (tests/v3d71_table_cases.rs's `Gl`).
struct Gl {
    ctx: *mut GlContext,
    _rig: Rig,
}

impl Gl {
    /// `tc_comps`: the components of the program's coordinate attribute
    /// (the GL core stages an array as rows of the attribute's size).
    fn new(tc_comps: usize) -> Gl {
        let rig = rig();
        assert_eq!(backend::init(), 0, "{:?}", log_lines());
        // SAFETY: the OSAL and the table are installed; the rig's lock makes
        // this the only context.
        let ctx = unsafe { gl_context_create(W as u32, W as u32) };
        assert!(!ctx.is_null());
        // SAFETY: the context is current.
        unsafe {
            glViewport(0, 0, W, W);
            program(tc_comps);
        }
        Gl { ctx, _rig: rig }
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: the context `new` made; nothing holds a reference to it.
        unsafe { gl_context_destroy(self.ctx) };
    }
}

/// A program reading two arrays: a position (location 0) and a coordinate
/// of two or three components (location 1).
unsafe fn program(tc_comps: usize) {
    let compile = |ty: GLenum, src: &str| {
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
    let vs = match tc_comps {
        2 => {
            "#version 300 es\nin vec2 a_pos;\nin vec2 a_tc;\nout vec3 v_tc;\n\
             void main() { gl_Position = vec4(a_pos, 0.0, 1.0); v_tc = vec3(a_tc, 0.0); }\n\0"
        }
        _ => {
            "#version 300 es\nin vec2 a_pos;\nin vec3 a_tc;\nout vec3 v_tc;\n\
             void main() { gl_Position = vec4(a_pos, 0.0, 1.0); v_tc = a_tc; }\n\0"
        }
    };
    let fs = "#version 300 es\nprecision mediump float;\nin vec3 v_tc;\nout vec4 o;\n\
              void main() { o = vec4(v_tc, 1.0); }\n\0";
    glAttachShader(prog, compile(GL_VERTEX_SHADER, vs));
    glAttachShader(prog, compile(GL_FRAGMENT_SHADER, fs));
    glBindAttribLocation(prog, 0, c"a_pos".as_ptr());
    glBindAttribLocation(prog, 1, c"a_tc".as_ptr());
    glLinkProgram(prog);
    let mut ok: GLint = 0;
    glGetProgramiv(prog, GL_LINK_STATUS, &mut ok);
    assert_ne!(ok, 0, "the program did not link: {:?}", log_lines());
    glUseProgram(prog);
}

/// A draw's client memory: positions (vec2), coordinates (`tc_comps`
/// floats a vertex) and 16-bit indices, each with bytes of its own so that
/// a piece read at another's address differs.
struct Arrays {
    pos: Vec<f32>,
    tc: Vec<f32>,
    tc_comps: usize,
    idx: Vec<u16>,
}

fn bytes_of<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: plain numbers, read as bytes.
    unsafe { core::slice::from_raw_parts(v.as_ptr() as *const u8, core::mem::size_of_val(v)) }
}

impl Arrays {
    /// A grid of `n` x `n` cells as dEQP's `PosTexCoordQuadGrid`: four
    /// vertices and six indices a cell (the indices wrap above 16 bits: a
    /// larger grid is drawn with `glDrawArrays`).
    fn grid(n: usize, tc_comps: usize, seed: u32) -> Arrays {
        let cells = n * n;
        let v = |i: usize, salt: u32| ((i as u32).wrapping_mul(2_654_435_761).wrapping_add(seed ^ salt) >> 8) as f32;
        let idx = (0..cells).flat_map(|c| [0, 2, 1, 2, 3, 1].map(|k| (c * 4 + k) as u16)).collect::<Vec<u16>>();
        Arrays {
            pos: (0..cells * 4 * 2).map(|i| v(i, 0x1111)).collect(),
            tc: (0..cells * 4 * tc_comps).map(|i| v(i, 0x2222)).collect(),
            tc_comps,
            idx,
        }
    }

    fn bytes(&self) -> usize {
        bytes_of(&self.pos).len() + bytes_of(&self.tc).len() + bytes_of(&self.idx).len()
    }

    /// dEQP's draw: both arrays and the indices from client memory.
    unsafe fn draw(&self) {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, self.pos.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, self.tc_comps as GLint, GL_FLOAT, 0, 0, self.tc.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawElements(GL_TRIANGLES, self.idx.len() as GLsizei, GL_UNSIGNED_SHORT, self.idx.as_ptr() as *const c_void);
    }
}

/// The data arena: the one allocation of `DATA_BYTES` (made at init).
fn arena() -> u32 {
    let a: Vec<u32> = all_allocs().iter().filter(|a| a.1 == DATA_BYTES).map(|a| a.0).collect();
    assert_eq!(a.len(), 1, "one allocation of the data arena's size: {a:x?}");
    a[0]
}

fn in_arena(addr: u32) -> bool {
    let a = arena();
    addr >= a && ((addr - a) as usize) < DATA_BYTES
}

/// Where draw `s` of job `k` reads `a`'s three pieces: `(address, bytes)`
/// of the positions, the coordinates and the indices, each checked to hold
/// the application's bytes as the job finds them.
fn pieces(k: &Kick, s: &Seen, a: &Arrays) -> [(u32, usize); 3] {
    let (pos, tc, idx) = (bytes_of(&a.pos), bytes_of(&a.tc), bytes_of(&a.idx));
    assert_eq!(s.attrs.len(), 2, "two attribute records: {s:x?}");
    let find = |want: &[u8], what: &str| {
        let hits: Vec<u32> = s.attrs.iter().copied().filter(|&at| k.at(at, want.len()) == want).collect();
        assert_eq!(hits.len(), 1, "one attribute record reads the {what}: {s:x?}");
        hits[0]
    };
    let i = s.indices.expect("an indexed draw");
    assert!(k.at(i, idx.len()) == idx, "the index buffer setup reads the indices");
    [(find(pos, "positions"), pos.len()), (find(tc, "coordinates"), tc.len()), (i, idx.len())]
}

/// The pieces outside the arena, each an allocation of its own that is
/// live when the job is submitted: their addresses.
fn outside(k: &Kick, pieces: &[(u32, usize)]) -> Vec<u32> {
    let mut out = vec![];
    for &(addr, bytes) in pieces {
        if in_arena(addr) {
            assert!(in_arena(addr + bytes as u32 - 1), "a piece in the arena ends in it");
            continue;
        }
        assert!(
            k.live.iter().any(|&(at, size)| at == addr && size >= bytes),
            "{addr:#x}: {bytes} bytes outside the arena are an allocation of their own, live at the submit"
        );
        out.push(addr);
    }
    out
}

fn freed(addr: u32) -> bool {
    all_allocs().iter().any(|a| a.0 == addr && a.2)
}

fn no_refusal(what: &str) {
    // SAFETY: a plain GL call.
    assert_eq!(unsafe { glGetError() }, GL_NO_ERROR, "{what}: {:?}", log_lines());
    assert_eq!(table71::refused_draws(), 0, "{what}: {:?}", logs_with(REFUSAL_PREFIX));
}

/* ---- the tests ------------------------------------------------------------------------ */

/// Set in the process that runs one test's body.
const CHILD: &str = "YAKOGL_V3D71_DATA_SPILL_CHILD";

/// True in the process that runs test `name`'s body. Otherwise runs this
/// binary again for that test alone, fails with its output if it fails, and
/// answers false: the caller returns.
fn alone(name: &str) -> bool {
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let out = std::process::Command::new(std::env::current_exe().expect("this test binary"))
        .args([name, "--exact", "--test-threads=1", "--nocapture"])
        .env(CHILD, "1")
        .output()
        .expect("run the test in a process of its own");
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).contains("1 passed"),
        "{name} in its own process: {}\n{}\n{}",
        out.status,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    false
}

/// dEQP texture.vertex.2d's draw is recorded whole: the pieces the arena
/// takes in it, the rest in memory of its own, every byte where the job's
/// records point, and that memory freed once the job has run. Revert check:
/// with `stage` refusing what the arena cannot take, the draw is
/// GL_OUT_OF_MEMORY and no job is submitted.
#[test]
fn deqp_vertex_2d_grid_draw_is_recorded_with_arrays_outside_the_arena() {
    if !alone("deqp_vertex_2d_grid_draw_is_recorded_with_arrays_outside_the_arena") {
        return;
    }
    let _g = Gl::new(2);
    let a = Arrays::grid(GRID, 2, 1);
    assert_eq!(a.bytes(), 2 * GRID_ARRAY + GRID_INDICES);
    // SAFETY: the context is current; the arrays outlive the draw.
    unsafe {
        a.draw();
        no_refusal("the grid draw");
        glFlush();
    }
    let ks = kicks();
    assert_eq!(ks.len(), 1, "one job: {:?}", log_lines());
    let ds = draws(&ks[0]);
    assert_eq!(ds.len(), 1, "one draw in it");
    let p = pieces(&ks[0], &ds[0], &a);
    let out = outside(&ks[0], &p);
    assert!(!out.is_empty() && out.len() < p.len(), "the arena takes what fits, the rest is outside: {p:x?}");
    assert_eq!(table71::data_spills(), (out.len(), out.len() as u32), "kept while the job runs");
    assert!(out.iter().all(|&at| !freed(at)), "not freed before the job has run");
    assert_eq!(logs_with("outgrew the job's data arena").len(), 1, "{:?}", log_lines());
    // SAFETY: the context is current.
    unsafe { glFinish() };
    assert_eq!(table71::data_spills().0, 0, "given back once the job has run");
    assert!(out.iter().all(|&at| freed(at)), "freed after the job: {:x?}", all_allocs());

    /* the next draw of the same size: recorded the same way, the first
     * job's pieces not named again */
    let b = Arrays::grid(GRID, 2, 2);
    // SAFETY: as above.
    unsafe {
        b.draw();
        no_refusal("the second grid draw");
        glFinish();
    }
    let ks = kicks();
    assert_eq!(ks.len(), 2, "{:?}", log_lines());
    let p2 = pieces(&ks[1], &draws(&ks[1])[0], &b);
    let out2 = outside(&ks[1], &p2);
    assert!(!out2.is_empty() && out2.iter().all(|at| !out.contains(at)), "{out:x?} then {out2:x?}");
    assert!(out2.iter().all(|&at| freed(at)));
    assert_eq!(table71::data_spills().0, 0);
}

/// A piece larger than the whole arena is staged outside it as well.
#[test]
fn one_array_larger_than_the_arena_is_recorded() {
    if !alone("one_array_larger_than_the_arena_is_recorded") {
        return;
    }
    let _g = Gl::new(2);
    let n = DATA_BYTES / 8 / 4 + 1; /* cells: n * 4 vec2 vertices above DATA_BYTES */
    let cells = n.isqrt() + 1;
    let a = Arrays::grid(cells, 2, 3);
    assert!(bytes_of(&a.pos).len() > DATA_BYTES);
    /* indices past 16 bits do not matter here: the arrays are staged whole */
    // SAFETY: the context is current; the arrays outlive the draw.
    unsafe {
        glBindBuffer(GL_ARRAY_BUFFER, 0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, a.pos.as_ptr() as *const c_void);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, a.tc.as_ptr() as *const c_void);
        glEnableVertexAttribArray(1);
        glDrawArrays(GL_TRIANGLES, 0, (cells * cells * 4 / 3 * 3) as GLsizei);
        no_refusal("the draw");
        glFlush();
    }
    let ks = kicks();
    assert_eq!(ks.len(), 1, "{:?}", log_lines());
    let ds = draws(&ks[0]);
    assert_eq!((ds.len(), ds[0].attrs.len(), ds[0].indices), (1, 2, None));
    let drawn = cells * cells * 4 / 3 * 3 * 8;
    let (pos, tc) = (&bytes_of(&a.pos)[..drawn], &bytes_of(&a.tc)[..drawn]);
    let at = |want: &[u8]| ds[0].attrs.iter().copied().find(|&at| ks[0].at(at, want.len()) == want);
    let (p, t) = (at(pos).expect("the positions"), at(tc).expect("the coordinates"));
    let out = outside(&ks[0], &[(p, drawn), (t, drawn)]);
    assert_eq!(out.len(), 2, "neither fits the arena");
    // SAFETY: the context is current.
    unsafe { glFinish() };
    assert!(out.iter().all(|&at| freed(at)));
    assert_eq!(table71::data_spills(), (0, 2));
}

/// The one-arena path of small draws is as it was: every piece in the
/// arena, and a queue of them is one job.
#[test]
fn small_draws_stay_in_the_arena() {
    if !alone("small_draws_stay_in_the_arena") {
        return;
    }
    let _g = Gl::new(2);
    let a = Arrays::grid(4, 2, 4);
    let b = Arrays::grid(5, 2, 5);
    // SAFETY: the context is current; the arrays outlive the draws.
    unsafe {
        a.draw();
        b.draw();
        a.draw();
        no_refusal("the small draws");
        glFinish();
    }
    let ks = kicks();
    assert_eq!(ks.len(), 1, "one job: {:?}", log_lines());
    let ds = draws(&ks[0]);
    assert_eq!(ds.len(), 3);
    for (s, arrays) in ds.iter().zip([&a, &b, &a]) {
        assert!(outside(&ks[0], &pieces(&ks[0], s, arrays)).is_empty());
    }
    assert_eq!(table71::data_spills(), (0, 0));
}

/// dEQP texture.vertex.cube's six draws of one frame (a 63 x 63 grid a
/// face): each fits the arena, so the queue is submitted when the arena is
/// full and no draw goes outside it.
#[test]
fn six_cube_grids_stay_in_the_arena() {
    if !alone("six_cube_grids_stay_in_the_arena") {
        return;
    }
    let _g = Gl::new(3);
    let faces: Vec<Arrays> = (0..6).map(|f| Arrays::grid(CUBE, 3, 10 + f)).collect();
    assert_eq!(faces[0].bytes(), CUBE_DRAW);
    // SAFETY: the context is current; the arrays outlive the draws.
    unsafe {
        for f in &faces {
            f.draw();
        }
        no_refusal("the cube grids");
        glFinish();
    }
    let ks = kicks();
    let mut n = 0;
    for k in &ks {
        for s in draws(k) {
            assert!(outside(k, &pieces(k, &s, &faces[n])).is_empty(), "face {n}");
            n += 1;
        }
    }
    assert_eq!(n, 6, "every face is drawn, in order: {:?}", log_lines());
    assert!(ks.len() > 1, "six of them do not fit one arena");
    assert_eq!(table71::data_spills(), (0, 0));
}

/// A draw that outgrows the arena behind queued draws: the queue is
/// submitted first, then the draw as a job's first, so the order holds.
#[test]
fn a_large_draw_behind_a_queue_follows_it() {
    if !alone("a_large_draw_behind_a_queue_follows_it") {
        return;
    }
    let _g = Gl::new(2);
    let small = Arrays::grid(4, 2, 6);
    let big = Arrays::grid(GRID, 2, 7);
    // SAFETY: the context is current; the arrays outlive the draws.
    unsafe {
        small.draw();
        big.draw();
        small.draw();
        no_refusal("the three draws");
        glFinish();
    }
    let ks = kicks();
    assert_eq!(ks.len(), 2, "the queue, then the large draw and what follows: {:?}", log_lines());
    let first = draws(&ks[0]);
    assert_eq!(first.len(), 1);
    assert!(outside(&ks[0], &pieces(&ks[0], &first[0], &small)).is_empty());
    let second = draws(&ks[1]);
    assert_eq!(second.len(), 2);
    let out = outside(&ks[1], &pieces(&ks[1], &second[0], &big));
    assert!(!out.is_empty());
    assert!(outside(&ks[1], &pieces(&ks[1], &second[1], &small)).is_empty(), "the next small draw is in the arena");
    assert!(out.iter().all(|&at| freed(at)));
    assert_eq!(table71::data_spills().0, 0);
}

/// No GPU memory for a piece: the draw is refused by name
/// (GL_OUT_OF_MEMORY), the piece it had staged outside the arena is given
/// back, no job is submitted, and the next draw is recorded.
#[test]
fn without_memory_the_draw_is_refused_and_what_it_staged_is_freed() {
    if !alone("without_memory_the_draw_is_refused_and_what_it_staged_is_freed") {
        return;
    }
    let _g = Gl::new(2);
    let small = Arrays::grid(4, 2, 8);
    /* two pieces, each larger than the arena */
    let cells = (DATA_BYTES / 8 / 4 + 1).isqrt() + 1;
    let a = Arrays::grid(cells, 2, 9);
    let piece = cells * cells * 4 / 3 * 3 * 8;
    assert!(piece > DATA_BYTES);
    let big = |a: &Arrays| {
        // SAFETY: the context is current; the arrays outlive the draw.
        unsafe {
            glBindBuffer(GL_ARRAY_BUFFER, 0);
            glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, a.pos.as_ptr() as *const c_void);
            glEnableVertexAttribArray(0);
            glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, a.tc.as_ptr() as *const c_void);
            glEnableVertexAttribArray(1);
            glDrawArrays(GL_TRIANGLES, 0, (piece / 8) as GLsizei);
            let e = glGetError();
            glFinish();
            e
        }
    };
    /* with memory it is drawn; after it, everything such a draw allocates
     * but its pieces is there (the GL core's scratch, the binner's
     * buffers) */
    assert_eq!(big(&a), GL_NO_ERROR, "{:?}", log_lines());
    assert_eq!((kicks().len(), table71::data_spills()), (1, (0, 2)));
    /* room for the first piece only */
    let end = all_allocs().iter().map(|a| (a.0 - GPU_BASE) as usize + a.1).max().unwrap().next_multiple_of(4096);
    let room = piece.next_multiple_of(4096) + 4096;
    gpu_block(GPU_BYTES - end - room);
    let before = all_allocs().len();
    assert_eq!(big(&a), GL_OUT_OF_MEMORY, "{:?}", log_lines());
    assert_eq!(table71::refused_draws(), 1);
    let line = format!("{REFUSAL_PREFIX}the draw's arrays do not fit the job's data arena");
    assert_eq!(logs_with(REFUSAL_PREFIX), vec![line], "{:?}", log_lines());
    assert_eq!(logs_with("no GPU memory for").len(), 1, "{:?}", log_lines());
    assert_eq!(kicks().len(), 1, "no job for the refused draw");
    let made = &all_allocs()[before..];
    assert_eq!(made.len(), 1, "the first piece had its memory: {made:x?}");
    assert!(made[0].1 == piece && made[0].2, "and it is freed with the refusal: {made:x?}");
    assert_eq!(table71::data_spills(), (0, 3));
    /* the table goes on */
    // SAFETY: as above.
    unsafe {
        small.draw();
        assert_eq!(glGetError(), GL_NO_ERROR, "{:?}", log_lines());
        glFinish();
    }
    let ks = kicks();
    assert_eq!(ks.len(), 2, "{:?}", log_lines());
    assert!(outside(&ks[1], &pieces(&ks[1], &draws(&ks[1])[0], &small)).is_empty());
}
