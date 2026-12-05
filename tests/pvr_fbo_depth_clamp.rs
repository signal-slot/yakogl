// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES3 `fbo.depth.depth_{write,test}_clamp` (10 cases: five depth
//! formats, two cases each) on the PowerVR online back end.
//!
//! Both cases draw a gradient depth writer whose value leaves [0, 1]:
//! `gl_FragDepth = mix(u_min, u_max, v_coord.x)` with min -1 and max 2
//! (es3fFboDepthbufferTests.cpp). `fbo-fix-designs.md` section 8 designs no
//! change of its own beyond the lock-checked `depthf` of pvr-depthf-olchk:
//! the shader is the same for every depth format (the format lives in the
//! FBO's ZLS words, not in the program), so this test pins, per format, what
//! the program must be: it writes depth (the record's `writes_depth` makes
//! the draw's pass DEPTH_FEEDBACK), the written value is clamped by a
//! saturating `fadd`, and the one `depthf` reads that clamped register and
//! carries `olchk`. The real back end's draw words cannot be built here (its
//! C command generators link only in the C builds), so no depth is read back.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_fbo_depth_clamp
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::compile_fragment;
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};

/// The compiler keeps its output in one arena: one compile at a time.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The five depth formats the dEQP cases use (GL_DEPTH_COMPONENT16, 24, 32F,
/// DEPTH24_STENCIL8, DEPTH32F_STENCIL8).
const FORMATS: [&str; 5] =
    ["DEPTH_COMPONENT16", "DEPTH_COMPONENT24", "DEPTH_COMPONENT32F", "DEPTH24_STENCIL8", "DEPTH32F_STENCIL8"];

/// The two cases' fragment shader, as dEQP sends it: the colour is flat and
/// the depth is the gradient. `test` reads the same value in a second pass.
fn deqp_source(min_max: (&str, &str)) -> String {
    format!(
        "#version 300 es\nuniform highp vec4 u_color;\nin highp vec2 v_coord;\n\
         layout(location = 0) out mediump vec4 o_color;\n\
         void main (void)\n{{\n    o_color = u_color;\n    gl_FragDepth = mix({}, {}, v_coord.x);\n}}\n",
        min_max.0, min_max.1
    )
}

/// Same, with the bounds as uniforms (dEQP passes u_min and u_max).
fn deqp_uniform_source() -> String {
    "#version 300 es\nuniform highp vec4 u_color;\nuniform highp float u_min;\nuniform highp float u_max;\n\
     in highp vec2 v_coord;\nlayout(location = 0) out mediump vec4 o_color;\n\
     void main (void)\n{\n    o_color = u_color;\n    gl_FragDepth = mix(u_min, u_max, v_coord.x);\n}\n"
        .to_string()
}

struct Rec {
    writes_depth: u8,
    image: Vec<u8>,
}

fn compile(src: &str) -> Rec {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment(&l.module, &l.reflection, a).unwrap_or_else(|e| panic!("chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Rec { writes_depth: rec.writes_depth, image: code.iter().flat_map(|w| w.to_le_bytes()).collect() }
    })
    .unwrap()
}

/// (name, `sat`, first source temporary, destination temporary, `olchk` of
/// the group) for one operation.
type Op = (&'static str, u32, Option<u32>, Option<u32>, Option<u32>);

/// Every operation of the image, in order.
fn ops(image: &[u8]) -> Vec<Op> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        for (_, ph, r) in g.instrs() {
            let Some(op) = ops_for(r, ph).next() else { continue };
            let s0 = g.lower.as_ref().and_then(|l| srcs(l)[0]).map(|o| o.index);
            let d0 = g.dst.as_ref().and_then(|d| dsts(d)[0]).map(|o| o.index);
            out.push((op.name, r.get("sat").unwrap_or(0), s0, d0, g.hdr.get("olchk")));
        }
        off += g.total;
    }
    out
}

/// One program's pins: depth named, one `depthf` with `olchk`, reading the
/// result of a saturating `fadd` (the [0, 1] clamp of ES 3.00 7.2).
fn check(what: &str, src: &str) {
    let r = compile(src);
    assert_eq!(r.writes_depth, 1, "{what}: the record names the depth output (DEPTH_FEEDBACK pass)");
    let p = ops(&r.image);
    let feeds: Vec<_> = p.iter().enumerate().filter(|(_, o)| o.0 == "depthf").collect();
    assert_eq!(feeds.len(), 1, "{what}: one depthf in {p:?}");
    let (at, f) = feeds[0];
    assert_eq!(f.4, Some(1), "{what}: depthf carries the output-lock check");
    let reg = f.2.unwrap_or_else(|| panic!("{what}: depthf reads no register"));
    assert!(
        p[..at].iter().any(|o| o.0 == "fadd" && o.1 == 1 && o.3 == Some(reg)),
        "{what}: depthf's t{reg} is not the result of a saturating fadd in {p:?}"
    );
    // the colour output is still written: no z-only program
    assert!(p.iter().any(|o| o.0 == "wdf"), "{what}: no wdf in {p:?}");
}

/// `depth_write_clamp` and `depth_test_clamp`, for each depth format: the
/// same program, so each format must get the same lock-checked, clamped
/// feedback. Both the literal bounds and the uniform form.
#[test]
fn clamp_cases_feed_back_a_clamped_lock_checked_depth() {
    for fmt in FORMATS {
        for case in ["depth_write_clamp", "depth_test_clamp"] {
            let what = format!("fbo.depth.{case} ({fmt})");
            check(&what, &deqp_source(("-1.0", "2.0")));
            check(&what, &deqp_uniform_source());
        }
    }
}

/// The depth written outside [0, 1] never reaches the ISP unclamped: the
/// saturating `fadd` precedes `depthf` and no other `depthf` source exists,
/// for a gradient that starts and ends outside the range in either direction.
#[test]
fn out_of_range_bounds_are_clamped_in_either_direction() {
    for bounds in [("-1.0", "2.0"), ("2.0", "-1.0"), ("-3.0", "-1.0"), ("1.5", "4.0")] {
        check(&format!("mix({}, {})", bounds.0, bounds.1), &deqp_source(bounds));
    }
}
