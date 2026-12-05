// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `gl_FragDepth` feedback tail of the PowerVR online back end, held to
//! what Mesa's pco builds (family `pvr-depthf-p0`, 21 AM62P dEQP-GLES3
//! rows: `shaders.fragdepth` 11 and `fbo.depth.depth_*_clamp` 10):
//!
//! - `depthf` always runs under p0 (`if(p0)`), and the group right before it
//!   is a fresh `tstz` into p0: pco's `lower_isp_fb` (`pco_nir_pvfio.c`)
//!   always ORs a sample-coverage test into the discard flag, so its
//!   `isp_feedback` (`pco_trans_nir.c`) always tests the flag into p0 with
//!   `tstz` and predicates `depthf` on it (`E1_Z1`). Without a discard the
//!   test reads the constant zero (special register 0), so p0 is set, and no
//!   p0 an `if`, a loop or an `fsinc` left behind reaches the feedback; with
//!   a discard it reads the kill flag (then `alphaf`, as before).
//! - the depth goes in through pco's port: loaded into `s0`, routed to the
//!   backend's `w0` by `is4 = fte` (pco_map.py group_map(O_DEPTHF):
//!   `iss=[('is[0]', 's0'), ('is[4]', 'fte')]`); the tail used to leave
//!   `is4` at `ft0`.
//! - the output-lock check (`olchk`) stays on every `depthf` group.
//!
//! Checked on all three tails that build a depth feedback: one colour
//! target (`build_fragment_shader_blended`, also with a class key and a
//! blend key), several RGBA8 outputs (`build_fragment_shader_outputs`) and a
//! mixed target list (`build_fragment_shader_targets`), for dEQP's eight
//! fragdepth programs and the `fbo.depth` clamp shape. HOST-ONLY: the host
//! model does not execute `depthf`, so there is no render check here; the
//! board cause of the 21 rows is not proven (the AM62P rerun is the check).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_depthf_p0
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::decode::{decode_group, Group};
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::listing::group_text;
use yakogl::shaderc::online::powervr::operands::srcs;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key, shc_blend_key_rt, SHC_BF_INV_SRC_ALPHA, SHC_BF_SRC_ALPHA, SHC_BLEND_KEY_REPLACE};
use yakogl::shaderc::{SHC_RT_F16X4, SHC_RT_RGBA8};
use yakogl::target_key::shc_blend_key_mixed;

/// The compiler keeps its output in one arena that every compile resets:
/// one compile at a time.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// One group of a program: its operation names, its listing text, the
/// header's `cc` and `olchk`, the ISS section's `is4` and the lower
/// section's first source.
#[derive(Debug)]
struct G {
    ops: Vec<&'static str>,
    text: String,
    cc: u32,
    olchk: u32,
    is4: Option<u32>,
    s0: Option<(u32, u32)>,
}

fn groups(image: &[u8]) -> Vec<G> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g: Group = decode_group(image, off).expect("decodes");
        let ops = g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next().map(|o| o.name)).collect();
        let mut text = String::new();
        group_text(&mut text, off, &g).expect("lists");
        out.push(G {
            ops,
            text,
            cc: g.hdr.get("cc").unwrap_or(0),
            olchk: g.hdr.get("olchk").unwrap_or(0),
            is4: g.iss.as_ref().and_then(|r| r.get("is4")),
            s0: g.lower.as_ref().and_then(|l| srcs(l)[0]).map(|o| (o.bank, o.index)),
        });
        off += g.total;
    }
    out
}

/// One fragment shader through the chain under `key`: (writes_depth, the
/// program's groups), or the refusal.
fn compile(src: &str, key: u32) -> Result<(u8, Vec<G>), String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("front end: {}", e.msg))?;
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).map_err(|e| format!("chain: {e:?}"))?;
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        let image: Vec<u8> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        Ok((rec.writes_depth, groups(&image)))
    })
    .unwrap()
}

/// `is4_sel`'s `fte` (isa_tables.rs: ft0 0, ft1 1, ft2 2, fte 3).
const IS4_FTE: u32 = 3;
/// The register bank of the special constants (`Arg::Special`).
const BANK_SPECIAL: u32 = 0;

/// The eight `shaders.fragdepth` programs that write `gl_FragDepth`
/// (es3fFragDepthTests.cpp), as dEQP sends them: (name, declarations, body).
const DEQP: [(&str, &str, &str); 8] = [
    ("const", "", "    gl_FragDepth = 0.5;\n"),
    ("uniform", "uniform highp float uf_half;\n", "    gl_FragDepth = uf_half;\n"),
    ("dynamic", "in highp vec2 v_coord;\n", "    gl_FragDepth = (v_coord.x+v_coord.y)*0.5;\n"),
    ("fragcoord_z", "", "    gl_FragDepth = gl_FragCoord.z;\n"),
    (
        "uniform_conditional_write",
        "uniform bool ub_true;\nin highp vec2 v_coord;\n",
        "    if (ub_true)\n        gl_FragDepth = (v_coord.x+v_coord.y)*0.5;\n",
    ),
    (
        "dynamic_conditional_write",
        "uniform bool ub_true;\nin highp vec2 v_coord;\n",
        "    mediump float d = (v_coord.x+v_coord.y)*0.5f;\n    if (v_coord.y < 0.5)\n        gl_FragDepth = d;\n    else\n        gl_FragDepth = 1.0 - d;\n",
    ),
    (
        "uniform_loop_write",
        "uniform int ui_two;\nuniform highp float uf_fourth;\nin highp vec2 v_coord;\n",
        "    gl_FragDepth = 0.0;\n    for (int i = 0; i < ui_two; i++)\n        gl_FragDepth += uf_fourth;\n",
    ),
    ("write_in_function", "in highp vec2 v_coord;\n", "    myfunc(v_coord);\n"),
];

fn deqp_source(name: &str, decl: &str, body: &str) -> String {
    let func = if name == "write_in_function" {
        "void myfunc (highp vec2 coord)\n{\n    gl_FragDepth = (coord.x+coord.y)*0.5;\n}\n"
    } else {
        ""
    };
    format!(
        "#version 300 es\nuniform highp vec4 u_color;\n{decl}layout(location = 0) out mediump vec4 o_color;\n\
         {func}void main (void)\n{{\n    o_color = u_color;\n{body}}}\n"
    )
}

/// The dEQP `fbo.depth.depth_{test,write}_clamp` fragment shader's shape: a
/// depth taken from a varying and written past [0, 1].
const FBO_CLAMP: &str = "#version 300 es\nin highp float v_z;\nin highp vec4 v_color;\n\
     layout(location = 0) out highp vec4 o_color;\nvoid main (void)\n{\n\
     o_color = v_color;\n    gl_FragDepth = v_z * 2.0 - 0.5;\n}\n";

/// `body` after one colour output, or after `n` of them.
fn with_outputs(n: usize, body: &str) -> String {
    let mut decl = String::new();
    let mut set = String::new();
    for i in 0..n {
        decl += &format!("layout(location = {i}) out vec4 o{i};\n");
        set += &format!("o{i} = c + float({i});\n");
    }
    format!(
        "#version 300 es\nprecision highp float;\nuniform vec4 c;\nuniform float d;\nin vec2 v;\n\
         {decl}void main() {{ {set} {body} }}\n"
    )
}

/// The one `depthf` group of a program and the group before it, checked:
/// `depthf` under p0 with the output-lock check and pco's source port, the
/// group before it a `tstz` writing p0. Returns the `tstz` group.
fn check_tail<'g>(what: &str, writes_depth: u8, p: &'g [G]) -> &'g G {
    assert_eq!(writes_depth, 1, "{what}: the record names the depth output");
    let at: Vec<usize> = p.iter().enumerate().filter(|(_, g)| g.ops.contains(&"depthf")).map(|(i, _)| i).collect();
    assert_eq!(at.len(), 1, "{what}: one depthf group, got {at:?}");
    let at = at[0];
    let d = &p[at];
    let listing: String = p.iter().map(|g| g.text.as_str()).collect();
    assert_eq!(d.olchk, 1, "{what}: depthf without olchk\n{listing}");
    assert_eq!(d.is4, Some(IS4_FTE), "{what}: depthf's is4 is not fte (pco's port)\n{listing}");
    assert!(d.s0.is_some(), "{what}: depthf loads no register into s0\n{listing}");
    assert!(at > 0, "{what}: depthf is the first group");
    let t = &p[at - 1];
    assert!(t.ops.contains(&"tst"), "{what}: the group before depthf is not a p0 test\n{listing}");
    /* the test writes p0, the feedback reads it: `if(p0)` in the header,
     * the same cc the discard feedback `alphaf` carries */
    let alphaf_cc = compile(&with_outputs(1, "if (v.x < 0.5) discard;"), 0)
        .unwrap()
        .1
        .into_iter()
        .find(|g| g.ops.contains(&"alphaf"))
        .expect("alphaf")
        .cc;
    assert_ne!(alphaf_cc, 0, "alphaf is predicated");
    assert_eq!(d.cc, alphaf_cc, "{what}: depthf not under p0\n{listing}");
    /* nothing between the test and the write writes p0 again: the depthf
     * group follows the test directly, and the wdf after it */
    assert!(p[at + 1..].iter().any(|g| g.ops.contains(&"wdf")), "{what}: no wdf after depthf\n{listing}");
    t
}

/// Without a discard: the fresh test reads the constant zero, so p0 is set
/// for every fragment, on dEQP's eight programs and the fbo clamp shape,
/// including those that write the depth after an `if`, a loop or in a
/// function (whose own p0 the test replaces).
#[test]
fn deqp_fragdepth_programs_take_a_fresh_p0_test() {
    let mut cases: Vec<(String, String)> =
        DEQP.iter().map(|(n, d, b)| (format!("dEQP {n}"), deqp_source(n, d, b))).collect();
    cases.push(("fbo.depth clamp".into(), FBO_CLAMP.into()));
    for (what, src) in &cases {
        let (wd, p) = compile(src, 0).unwrap_or_else(|e| panic!("{what}: {e}"));
        let t = check_tail(what, wd, &p);
        assert_eq!(t.s0.map(|s| s.0), Some(BANK_SPECIAL), "{what}: the test does not read a special constant: {t:?}");
        assert_eq!(t.s0.map(|s| s.1), Some(0), "{what}: the test does not read the constant zero: {t:?}");
    }
}

/// With a discard: the test is the kill test of the flag (a temporary, not
/// the constant), `alphaf` and `depthf` both under its p0, as before.
#[test]
fn with_a_discard_the_kill_test_is_the_p0_test() {
    for body in [
        "if (v.x < 0.5) discard; gl_FragDepth = d;",
        "if (v.x < 0.5) discard; if (v.y < 0.5) gl_FragDepth = v.x; else gl_FragDepth = d;",
    ] {
        let (wd, p) = compile(&with_outputs(1, body), 0).unwrap_or_else(|e| panic!("{body}: {e}"));
        assert_eq!(wd, 1);
        let at = p.iter().position(|g| g.ops.contains(&"depthf")).expect("depthf");
        let d = &p[at];
        assert_eq!(d.olchk, 1, "{body}");
        assert_eq!(d.is4, Some(IS4_FTE), "{body}");
        let tst = p[..at].iter().rposition(|g| g.ops.contains(&"tst")).expect("a kill test");
        assert!(p[tst + 1..at].iter().all(|g| g.ops.iter().all(|o| *o == "alphaf")), "{body}: {p:#?}");
        assert_ne!(p[tst].s0.map(|s| s.0), Some(BANK_SPECIAL), "{body}: the kill test reads the flag");
        let a = p.iter().find(|g| g.ops.contains(&"alphaf")).expect("alphaf");
        assert_eq!(a.cc, d.cc, "{body}: alphaf and depthf under the same p0");
    }
}

/// The three tails: one target (plain, RGBA16F class, blend variant),
/// several RGBA8 outputs, a mixed RGBA8 + RGBA16F list.
#[test]
fn every_depth_tail_takes_the_p0_test_and_the_port() {
    let blend = shc_blend_key(SHC_BF_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA, SHC_BF_SRC_ALPHA, SHC_BF_INV_SRC_ALPHA, 0, 0);
    let mixed = shc_blend_key_mixed(&[shc_blend_key_rt(SHC_RT_RGBA8), shc_blend_key_rt(SHC_RT_F16X4)])
        .expect("RGBA8 beside RGBA16F is a mix");
    let dynamic = "if (v.y < 0.5) gl_FragDepth = v.x; else gl_FragDepth = d;";
    let cases = [
        ("one RGBA8 target", 1, 0),
        ("one RGBA16F target", 1, SHC_BLEND_KEY_REPLACE | shc_blend_key_rt(SHC_RT_F16X4)),
        ("one target, blended", 1, blend),
        ("two RGBA8 outputs", 2, 0),
        ("RGBA8 beside RGBA16F", 2, mixed),
    ];
    for (what, n, key) in cases {
        for body in ["gl_FragDepth = d;", dynamic] {
            let what = format!("{what}: {body}");
            let (wd, p) = compile(&with_outputs(n, body), key).unwrap_or_else(|e| panic!("{what}: {e}"));
            let t = check_tail(&what, wd, &p);
            assert_eq!(t.s0, Some((BANK_SPECIAL, 0)), "{what}: {t:?}");
        }
    }
}

/// A program that writes no depth has neither the feedback nor the extra
/// test.
#[test]
fn no_depth_no_test() {
    let (wd, p) = compile(&with_outputs(1, ""), 0).expect("compiles");
    assert_eq!(wd, 0);
    assert!(p.iter().all(|g| !g.ops.contains(&"depthf") && !g.ops.contains(&"tst")), "{p:#?}");
}
