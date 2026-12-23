// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The dEQP-GLES3 `transform_feedback.array_element` shaders on the PowerVR
//! online compiler: what compiles, the varying layout, and where the mat3 and
//! mat4 shapes are refused: at link (docs/notes/pvr-tf-mat-varyings.md).
//!
//! dEQP's `ArrayElementCase` (es3fTransformFeedbackTests.cpp:1498-1509)
//! declares `v_varA[3]` and `v_varB[4]` of the case's type, one vertex
//! attribute per column of every element (`genShaderSources`, :354-458), and
//! a fragment shader that reads every column. The separate and interleaved
//! groups compile the same two sources (the buffer mode only names the
//! captured elements at link); `points` adds `gl_PointSize = 1.0`. A matCxR
//! case therefore reads 7 x C varying vectors and declares 1 + 7 x C
//! attributes:
//!
//! - mat2, mat2x3, mat2x4: 14 vectors, 15 attributes. Within ES 3.0's limits;
//!   both stages compile, and the layout is pinned below.
//! - mat3x2, mat3, mat3x4: 21 vectors, 22 attributes; mat4x2, mat4x3, mat4: 28
//!   vectors, 29 attributes. Above MAX_VARYING_VECTORS (15 on the PowerVR,
//!   src/core/gl_limits.rs) and MAX_VERTEX_ATTRIBS (16). dEQP expects the
//!   compile to succeed and the LINK to fail, which it reports as
//!   NotSupported ("Implementation limits execeeded", :1034-1035, from
//!   `isProgramSupported`'s attribute count, :254-277).
//!
//! What the PowerVR does with the mat3/mat4 shapes: the vertex shader
//! compiles to a record whose attribute layout waits for the link
//! (`layout_at_link`, src/shaderc/online/codegen.rs), and the GL link refuses
//! its attributes. The fragment shader reads more varying vectors than the
//! PowerVR iterates (16: the `ShcShader` record's rows, the PDS coefficient
//! program; the GL reports 15). `build_fragment` in
//! src/shaderc/online/powervr/chain.rs still says so
//! (`TooManyFragmentVaryings`), and `compile_powervr` turns that into a
//! record with no code and `layout_at_link` (`deferred_fragment`): the
//! compile succeeds, and the back end's link (`online_link`,
//! src/shaderc/online/backend.rs) refuses every program that holds it, the
//! link failure dEQP expects. Before that fix (pinned as a refusal by
//! 9dc82bbd0) the compile failed, and dEQP threw "Compile failed" (:1043), an
//! AM62P Fail. The boundary stays 16 vectors in code; the 17th now defers to
//! the link (docs/notes/pvr-tf-mat-varyings.md, section 3).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_tf_mat_varyings
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use core::ffi::{c_char, CStr};
use std::sync::Mutex;
use yakogl::shaderc::online::{reflect, sema::Stage, store};
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// `-EINVAL`: the back end's link error (src/shaderc/online/backend.rs
/// `online_link`).
const EINVAL: i32 = 22;

/// The matrix types of `transform_feedback.array_element` (dEQP's
/// `basicTypes`): (GLSL name, columns, rows).
const MATRICES: [(&str, usize, usize); 9] = [
    ("mat2", 2, 2),
    ("mat2x3", 2, 3),
    ("mat2x4", 2, 4),
    ("mat3x2", 3, 2),
    ("mat3", 3, 3),
    ("mat3x4", 3, 4),
    ("mat4x2", 4, 2),
    ("mat4x3", 4, 3),
    ("mat4", 4, 4),
];
const PRECISIONS: [&str; 3] = ["lowp", "mediump", "highp"];
/// `v_varA[3]`, `v_varB[4]`.
const ARRAYS: [(&str, usize); 2] = [("varA", 3), ("varB", 4)];

fn vec_of(rows: usize) -> String {
    format!("vec{rows}")
}

/// The vertex and fragment source of one `array_element` case, as
/// `genShaderSources` writes them (`points`: the `gl_PointSize` line).
fn deqp_sources(ty: &str, cols: usize, rows: usize, prec: &str, points: bool) -> (String, String) {
    let mut v = String::from("#version 300 es\nin highp vec4 a_position;\n");
    let mut f = String::from(
        "#version 300 es\nlayout(location = 0) out mediump vec4 o_color;\nuniform highp vec4 u_scale;\nuniform highp vec4 u_bias;\n",
    );
    for (n, len) in ARRAYS {
        for e in 0..len {
            for c in 0..cols {
                v += &format!("in {prec} {} a_{n}_e{e}_c{c};\n", vec_of(rows));
            }
        }
    }
    for (n, len) in ARRAYS {
        v += &format!("smooth out {prec} {ty} v_{n}[{len}];\n");
        f += &format!("smooth in {prec} {ty} v_{n}[{len}];\n");
    }
    v += "\nvoid main (void)\n{\n\tgl_Position = a_position;\n";
    if points {
        v += "\tgl_PointSize = 1.0;\n";
    }
    f += "\nvoid main (void)\n{\n\thighp vec4 res = vec4(0.0);\n";
    for (n, len) in ARRAYS {
        for e in 0..len {
            for c in 0..cols {
                v += &format!("\tv_{n}[{e}][{c}] = a_{n}_e{e}_c{c};\n");
                let read = match rows {
                    2 => format!("vec2(v_{n}[{e}][{c}]).xxyy"),
                    3 => format!("vec3(v_{n}[{e}][{c}]).xyzx"),
                    _ => format!("vec4(v_{n}[{e}][{c}])"),
                };
                f += &format!("\tres += {read};\n");
            }
        }
    }
    v += "}\n";
    f += "\to_color = res * u_scale + u_bias;\n}\n";
    (v, f)
}

/// One record row: (name, location, components, vtxout_off).
type Row = (String, u8, u8, u8);

struct Compiled {
    rc: i32,
    log: String,
    rows: Vec<Row>,
    layout_at_link: u8,
    has_code: bool,
    sh: ShcShader,
}

/// One compile, the arena kept: the caller holds `COMPILING` and resets it.
fn compile_kept(stage: u32, src: &str) -> Compiled {
    let mut out = ShcShader::ZERO;
    let mut log = [0 as c_char; 1024];
    let text = format!("{src}\0");
    let compile = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { compile(stage, text.as_ptr() as *const c_char, &mut out, log.as_mut_ptr(), log.len()) };
    // SAFETY: the back end NUL-terminates the log it was handed.
    let log = unsafe { CStr::from_ptr(log.as_ptr()) }.to_string_lossy().into_owned();
    let n = usize::from(out.num_varyings).min(out.varyings.len());
    let rows = out.varyings[..n]
        .iter()
        .map(|v| {
            // SAFETY: the record's names are NUL-terminated within their 32 bytes.
            let name = unsafe { CStr::from_ptr(v.name.as_ptr()) }.to_string_lossy().into_owned();
            (name, v.location, v.components, v.vtxout_off)
        })
        .collect();
    let has_code = !out.usc.is_null() && out.usc_dw != 0;
    Compiled { rc, log, rows, layout_at_link: out.layout_at_link, has_code, sh: out }
}

fn compile(stage: u32, src: &str) -> Compiled {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    compile_kept(stage, src)
}

/// Both stages compiled and linked by the back end: (link rc, link log).
fn link(vs: &str, fs: &str) -> (i32, String) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let v = compile_kept(SHC_STAGE_VERTEX, vs);
    assert_eq!(v.rc, 0, "vertex: {}", v.log);
    let mut f = compile_kept(SHC_STAGE_FRAGMENT, fs);
    assert_eq!(f.rc, 0, "fragment: {}", f.log);
    let link = yakogl::shaderc::online::SHC_ONLINE.link.expect("the online back end links");
    let mut log = [0 as c_char; 1024];
    // SAFETY: two shaders the back end handed out, and a log of the size announced.
    let rc = unsafe { link(&v.sh, &mut f.sh, log.as_mut_ptr(), log.len()) };
    // SAFETY: the back end NUL-terminates the log it was handed.
    (rc, unsafe { CStr::from_ptr(log.as_ptr()) }.to_string_lossy().into_owned())
}

/// The varyings a stage declares, from the front end's reflection: (name,
/// location, components, elements).
fn declared_varyings(stage: Stage, src: &str) -> Vec<(String, u8, u8, u8)> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let src = a.alloc_str(src).expect("scratch for the source");
        let Ok(i) = reflect::interface(a, stage, src) else { panic!("the front end reads the source") };
        i.reflection.varyings.iter().map(|v| (v.name.to_string(), v.location, v.components, v.count)).collect()
    })
    .expect("the scratch arena is free")
}

/// The rows a record carries for `v_varA[3]`, `v_varB[4]` of a matCxR: one
/// per column of every element, `v_varA`, `v_varA[1]`, ... (the element
/// column index flattened), locations from 0, packed after gl_Position's
/// four dwords with no gaps.
fn expected_rows(cols: usize, rows: usize) -> Vec<Row> {
    let mut out = Vec::new();
    let mut off = 4usize;
    for (n, len) in ARRAYS {
        for k in 0..len * cols {
            let name = if k == 0 { format!("v_{n}") } else { format!("v_{n}[{k}]") };
            out.push((name, out.len() as u8, rows as u8, off as u8));
            off += rows;
        }
    }
    out
}

/// The mat2 shapes (14 vectors, 15 attributes) compile in both stages, and
/// the two records carry the same 14 rows: names, locations, widths and the
/// packed vertex-output offsets the fragment iterators read from.
#[test]
fn mat2_shapes_compile_with_the_packed_layout() {
    for (ty, cols, rows) in MATRICES.iter().copied().filter(|m| m.1 == 2) {
        for prec in PRECISIONS {
            for points in [false, true] {
                let (vs, fs) = deqp_sources(ty, cols, rows, prec, points);
                let v = compile(SHC_STAGE_VERTEX, &vs);
                assert_eq!(v.rc, 0, "{prec} {ty} vertex: {}", v.log);
                assert_eq!(v.layout_at_link, 0, "{prec} {ty}: 15 attributes fit, no layout at link");
                let f = compile(SHC_STAGE_FRAGMENT, &fs);
                assert_eq!(f.rc, 0, "{prec} {ty} fragment: {}", f.log);
                let want = expected_rows(cols, rows);
                assert_eq!(want.len(), 14);
                assert_eq!(v.rows, want, "{prec} {ty} (points {points}): the vertex outputs");
                assert_eq!(f.rows, want, "{prec} {ty} (points {points}): the fragment inputs");
            }
        }
    }
}

/// The mat3 and mat4 shapes: the vertex shader compiles, its 22 or 29
/// attributes leaving the layout to the link (`layout_at_link`), where the GL
/// refuses them against MAX_VERTEX_ATTRIBS 16 as dEQP expects.
#[test]
fn mat3_mat4_vertex_shaders_compile_with_the_layout_at_link() {
    for (ty, cols, rows) in MATRICES.iter().copied().filter(|m| m.1 > 2) {
        for prec in PRECISIONS {
            for points in [false, true] {
                let (vs, _) = deqp_sources(ty, cols, rows, prec, points);
                let v = compile(SHC_STAGE_VERTEX, &vs);
                assert_eq!(v.rc, 0, "{prec} {ty} vertex: {}", v.log);
                assert_eq!(v.layout_at_link, 1, "{prec} {ty}: {} attributes wait for the link", 1 + 7 * cols);
            }
        }
    }
}

/// The mat3 and mat4 fragment shaders read 21 or 28 varying vectors, more
/// than the 16 the PowerVR iterates. They compile (dEQP: no "Compile
/// failed", es3fTransformFeedbackTests.cpp:1043) to a record with no code,
/// no rows and `layout_at_link`, and the back end's link refuses the
/// program as the varying limit's link error, which dEQP reports as
/// NotSupported. Pinned as a compile refusal by 9dc82bbd0 before the fix.
#[test]
fn mat3_mat4_fragment_shaders_compile_and_the_link_refuses_them() {
    for (ty, cols, rows) in MATRICES.iter().copied().filter(|m| m.1 > 2) {
        for prec in PRECISIONS {
            for points in [false, true] {
                let (vs, fs) = deqp_sources(ty, cols, rows, prec, points);
                let f = compile(SHC_STAGE_FRAGMENT, &fs);
                assert_eq!(f.rc, 0, "{prec} {ty} fragment ({} vectors): {}", 7 * cols, f.log);
                assert_eq!(f.layout_at_link, 1, "{prec} {ty} fragment: the varying count is the link's");
                assert!(!f.has_code && f.rows.is_empty(), "{prec} {ty} fragment: a record with no code");
                let (rc, log) = link(&vs, &fs);
                assert_eq!(rc, -EINVAL, "{prec} {ty} (points {points}) link: {log}");
                assert!(log.contains("GL_MAX_VARYING_VECTORS"), "{prec} {ty} link: {log}");
            }
        }
    }
}

/// Every varying the mat3 and mat4 cases capture keeps its declaration in
/// both stages: `v_varA[3]` at location 0, `v_varB[4]` after its 3 x C
/// locations, each element C columns (one location each) of R components. The buffer mode
/// names these at link (glTransformFeedbackVaryings), so the layout the
/// front end gives is the one the capture would read.
#[test]
fn mat3_mat4_captured_varyings_keep_their_location_and_components() {
    for (ty, cols, rows) in MATRICES.iter().copied().filter(|m| m.1 > 2) {
        for prec in PRECISIONS {
            let (vs, fs) = deqp_sources(ty, cols, rows, prec, false);
            let want = vec![
                ("v_varA".to_string(), 0u8, rows as u8, 3u8),
                ("v_varB".to_string(), (3 * cols) as u8, rows as u8, 4u8),
            ];
            assert_eq!(declared_varyings(Stage::Vertex, &vs), want, "{prec} {ty}: the vertex outputs");
            assert_eq!(declared_varyings(Stage::Fragment, &fs), want, "{prec} {ty}: the fragment inputs");
        }
    }
}

/// A fragment shader reading `n` `vec4` varyings.
fn reads_vec4s(n: usize) -> String {
    let mut f = String::from("#version 300 es\nprecision highp float;\nout vec4 o;\n");
    for i in 0..n {
        f += &format!("in vec4 v{i};\n");
    }
    f += "void main() {\n\tvec4 r = vec4(0.0);\n";
    for i in 0..n {
        f += &format!("\tr += v{i};\n");
    }
    f += "\to = r;\n}\n";
    f
}

/// The exact boundary: 16 varying vectors read (a whole record) compile
/// to code, each its own row of four components packed from offset 4; the
/// 17th leaves the shader to the link, which refuses it. Columns and array
/// elements count as vectors alike (the mat2 rows above), so the 21 and 28
/// of the mat3 and mat4 shapes are 5 and 12 past it.
#[test]
fn sixteen_varying_vectors_compile_and_seventeen_wait_for_the_link() {
    let f = compile(SHC_STAGE_FRAGMENT, &reads_vec4s(16));
    assert_eq!(f.rc, 0, "16 vec4 inputs: {}", f.log);
    assert_eq!(f.layout_at_link, 0);
    assert!(f.has_code);
    let want: Vec<Row> = (0..16).map(|i| (format!("v{i}"), i as u8, 4, 4 + 4 * i as u8)).collect();
    assert_eq!(f.rows, want);
    let f = compile(SHC_STAGE_FRAGMENT, &reads_vec4s(17));
    assert_eq!(f.rc, 0, "17 vec4 inputs: {}", f.log);
    assert_eq!(f.layout_at_link, 1, "17 vec4 inputs: deferred to the link");
    assert!(!f.has_code && f.rows.is_empty());
    let vs = "#version 300 es\nin vec4 a;\nvoid main() { gl_Position = a; }\n";
    let (rc, log) = link(vs, &reads_vec4s(17));
    assert_eq!(rc, -EINVAL, "17 vec4 inputs, link: {log}");
    assert!(log.contains("GL_MAX_VARYING_VECTORS"), "17 vec4 inputs, link: {log}");
}
