// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The M4 forms of the OK3572-C S2 slices at 02d37ba7 on the Mali's shader
//! NIR path (feature `mali-shader-nir`, src/shaderc/online/mali/snir/,
//! issue #11251, docs/notes/mali-shader-nir.md; plan #494 item
//! snir-m4forms, group G6 of snir-map-s2). M4 is the note's milestone of
//! control flow: each of these five dEQP-GLES2 cases is refused on the old
//! path, and the path refused it at a statement or control-flow site of
//! the translation (snir/from_ir/):
//!
//! - `fragment_ops.interaction.basic_shader.10` and `.61`: an expression
//!   statement of a vector `!=` (`e != f;`), a `Bany` nothing reads, was
//!   refused as "a reduction (Ball, Bany) of no compare of its own"
//!   (int_bool.rs). GLSL's dead code removes the statement, and
//!   statements::dropped had already left it no reader: such a reduction
//!   is not made now.
//! - `fragment_ops.interaction.basic_shader.99`: `g = float(g);` of a
//!   mediump output was refused as "a mediump variable of one lane read
//!   alone at 32 bits" (statements.rs `lone_medium_reads`). A lone
//!   dereference is not lowered (lower_precision.cpp:837-843): when each
//!   reader of such a read is a 32-bit operation or a store, the read is
//!   High in the precision table the translation reads. The ten
//!   `deqp_snsc_*` references of the same refusal (plan #435 item
//!   snsite-c-refs) are checked too ([`LONE_READS`]).
//! - `shaders.operator.sequence.side_effects.affect_or` and
//!   `affect_ternary`: a call inside a `||` or a `?:` with side effects,
//!   which the front end makes an `if` storing each operand into one
//!   temporary (lower.rs `short_circuit`, `Expr::Select`), as ast_to_hir's
//!   `or_tmp` and `conditional_tmp`. The `if` that holds the call's body
//!   and the caller's store after it was taken for the call's (cf.rs
//!   `group_list`: "a call whose body the control flow does not keep
//!   whole"); a mediump result's `_retval` in a branch was refused
//!   (user_calls.rs); and the temporary, one constant store in one branch
//!   and another store in the other, was taken for a constructor's, its
//!   constant lanes moved to the other branch (glsl_ir.rs `ctors`). Now an
//!   item that holds values past the body is the caller's, the call in a
//!   branch is built as in `main`'s body, and a temporary stored in two
//!   statement lists is no constructor's.
//!
//! [`EQUAL`] and [`LONE_READS`] pin the programs that are Mesa's words on
//! the path and in the product; [`OPEN`] names each other program with
//! the first thing that is not Mesa's (a refusal's text, or a stage's
//! first differing word), so a change of either state fails here and the
//! list is updated with it.
//!
//! Each program is a reference pair `tools/mali/testdata/<name>.{vert,frag,
//! expect.json}` of the DEQP_ES2_PROGRAMS harvest (tools/cts/deps.toml),
//! drawn with `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument
//! shim` (Mesa 26.2.1, panfrost on the drm-shim, uniform values on); each
//! `.license` names its dEQP-GLES2 case.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_m4forms
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The G6 programs that are Mesa's words on the path.
const EQUAL: &[&str] = &[
    /* basic_shader.10: the vertex shader's dead `ivec3 != ...;` */
    "deqp_snir_m4f_bs10",
    /* basic_shader.99: `g = float(g);` */
    "deqp_snir_m4f_bs99",
    /* the calls in a branch */
    "deqp_snir_m4f_affect_or",
    "deqp_snir_m4f_affect_ternary",
];

/// The references of the lone-read refusal (tools/mali/testdata/
/// deqp_snsc_*) that are Mesa's words on the path with it gone. The other
/// two stop elsewhere: `deqp_snsc_allf40` at "a value read through two
/// different swizzles of swizzles", `deqp_snsc_tex24` at "a look-up and a
/// uniform of the block".
const LONE_READS: &[&str] = &[
    "deqp_snsc_basic99",
    "deqp_snsc_bec1",
    "deqp_snsc_bec48",
    "deqp_snsc_condc81",
    "deqp_snsc_condf5",
    "deqp_snsc_exp38",
    "deqp_snsc_sconv4",
    "deqp_snsc_sconv47",
];

/// The G6 programs that are not yet, each with the start of the first
/// thing that is not Mesa's.
const OPEN: &[(&str, &str)] = &[
    /* basic_shader.61: past the dead reduction, its flat varying (plan
     * #494 item snir-flat-vary) */
    ("deqp_snir_m4f_bs61", "the product's shader NIR program: a flat varying (the frame's provoking-vertex rule)"),
];

/// The path's program of `vs` and `fs`, or its refusal's text.
fn program(vs: &str, fs: &str) -> Result<mali_ref::Pair, String> {
    let _keep = yakogl::shaderc::online::store::begin_keep().expect("no compile holds the keep arena");
    let mut buf = vec![0u8; 64 << 20];
    let a = yakogl::shaderc::online::arena::Arena::new(&mut buf);
    let src = product::Sources { vs: vs.as_bytes(), fs: fs.as_bytes(), map: None };
    let p = match product::compile_program(src, &a) {
        Ok(p) => p,
        Err(PassError::Refused { pass, shape }) => return Err(format!("{pass}: {shape}")),
        Err(PassError::Mali(e)) => return Err(format!("{e:?}")),
    };
    let stage = |c: &yakogl::shaderc::online::mali::StageCode<'_>| mali_ref::Stage {
        code: c.code.to_vec(),
        work_reg_count: c.info.work_reg_count,
        preload: c.info.preload,
        secondary: c.info.secondary.map(|s| (s.offset, s.preload, s.work_reg_count)),
        no_psiz: c.info.no_psiz_offset,
        fau: c.info.fau.to_vec(),
        uniforms: Vec::new(),
    };
    Ok(mali_ref::Pair { vs: stage(&p.vs), fs: stage(&p.fs) })
}

/// The first thing of `name` that is not Mesa's on the path, or `None`.
/// The FAU words are the record's (mali::record fills them from the
/// program's layout after the path), not the path's.
fn first_difference(name: &str) -> Option<String> {
    let r = mali_ref::Reference::load(name);
    match program(&r.vs, &r.fs) {
        Ok(pair) => mali_ref::differences(&r, &pair).into_iter().find(|d| !d.contains(": FAU words ours")),
        Err(e) => Some(e),
    }
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

#[test]
fn each_equal_m4_form_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let bad: Vec<String> =
        EQUAL.iter().chain(LONE_READS).filter_map(|n| first_difference(n).map(|d| format!("{n}: {d}"))).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_equal_m4_form_is_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in EQUAL.iter().chain(LONE_READS) {
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_open_m4_form_stops_where_this_list_says() {
    let _one = serial();
    let mut bad = Vec::new();
    for (name, first) in OPEN {
        match first_difference(name) {
            Some(d) if d.starts_with(first) => {}
            Some(d) => bad.push(format!("{name}: now `{d}` (the list says `{first}`)")),
            None => bad.push(format!("{name}: Mesa's words now: move it to EQUAL")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// A vector `!=` or `==` whose value nothing reads is no refusal: GLSL's
/// dead code removes the statement.
#[test]
fn a_dead_vector_compare_statement_is_dropped() {
    let _one = serial();
    let vs = "attribute vec4 p;\nattribute float n;\nvarying mediump vec4 v;\n\
              void main() {\n    gl_Position = p;\n    v = vec4(n);\n    ivec3(1, 2, 3) != ivec3(n);\n    \
              vec2(n) == vec2(0.5);\n}\n";
    let fs = "precision mediump float;\nvarying mediump vec4 v;\nvoid main() { gl_FragColor = v; }\n";
    if let Err(e) = program(vs, fs) {
        panic!("the path refuses: {e}");
    }
}
