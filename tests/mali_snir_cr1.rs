// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Contract CR1 (docs/notes/mali-ctrlres-lowering.md): fragment `if`s
//! nested under a run-time `if`, `else if` ladders included, on the Mali's
//! shader NIR path (feature `mali-shader-nir`, src/shaderc/online/mali/snir/,
//! issue #11251, docs/notes/mali-shader-nir.md); plan #494 item
//! snir-cr1-nested2.
//!
//! CR1's dEQP programs are random.conditionals fragment 79, 82, 88, 94 and
//! combined 79, 88, and fragment.39 beside them. The path gives Mesa's words
//! for the nested `if`s with no lowering of its own (Mesa's NIR flattens
//! them, `nir_opt_peephole_select`); pinned elsewhere, and not again here:
//! fragment.79 (`deqp_ctrlflow_fs_int_cond_colour`), fragment.94
//! (`deqp_ctrlres_fs_int_elseif_nested`) and fragment.39
//! (`deqp_ctrlres_fs_float_ne_const_nested`) in tests/mali_snir_matched.rs,
//! fragment.82 (`deqp_ctrlres_fs_ivec_nested`) in
//! tests/mali_snir_fopform_s0.rs. This test pins:
//!
//! - `deqp_snir_cr1_comb79`: combined.79, whose fragment shader is
//!   fragment.79's beside a vertex shader with `if (true)` / `else if`.
//! - `deqp_snir_cr1_intk_mul`, `deqp_snir_cr1_intk_add` (written by hand):
//!   an integer product `int(n * 8.0) * i * 3` and sum `int(n * 4.0) + i +
//!   7` (`i` a `const int`) under a nested `if` and an `else if`. GLSL's
//!   `reassociate_constant` (opt_algebraic.cpp:175-216) takes integer trees
//!   and any constant expression; the path now makes that swap too
//!   (`glsl::passes_nir`, `Tree::reassoc_op`; the `const` read made its
//!   literal first, nir/glsl_const.rs `reassociated_int`), where it refused
//!   every such tree before.
//!
//! Left refused by name: fragment.88 (`deqp_ctrlres_fs_int_nested_bool`),
//! whose `int q = int(n) * i * r; int p = q * 1;` has GLSL's swap cross the
//! grafted `q` and move an expression (`int(n)`), not a variable's read
//! (nir/from_ir/reassoc.rs, `integer_trees`); combined.88 (the swizzle of a
//! swizzle, owned by plan item snir-swzswz).
//!
//! The references (tools/mali/testdata/, Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`) were drawn with
//! `tools/mali/deqp_ref.sh <vert> <frag> tools/mali/testdata/<name> --instrument shim`.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_cr1
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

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

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

fn on_the_path(name: &str) {
    let _one = serial();
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the path refuses: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
    assert!(d.is_empty(), "{name}: the path differs:\n  {}", d.join("\n  "));
}

fn in_the_product(name: &str) {
    let _one = serial();
    match mali_ref::outcome(name) {
        Ok(d) => assert!(d.is_empty(), "{name}: the product differs:\n  {}", d.join("\n  ")),
        Err(e) => panic!("{name}: the product refuses: {e}"),
    }
}

#[test]
fn combined_79_is_mesa_s_words_on_the_path() {
    on_the_path("deqp_snir_cr1_comb79");
}

#[test]
fn combined_79_is_mesa_s_words_in_the_product() {
    in_the_product("deqp_snir_cr1_comb79");
}

#[test]
fn nested_integer_product_is_mesa_s_words_on_the_path() {
    on_the_path("deqp_snir_cr1_intk_mul");
}

#[test]
fn nested_integer_product_is_mesa_s_words_in_the_product() {
    in_the_product("deqp_snir_cr1_intk_mul");
}

#[test]
fn else_if_integer_sum_is_mesa_s_words_on_the_path() {
    on_the_path("deqp_snir_cr1_intk_add");
}

#[test]
fn else_if_integer_sum_is_mesa_s_words_in_the_product() {
    in_the_product("deqp_snir_cr1_intk_add");
}

/// fragment.88: the swap across the grafted `q` stays refused by name.
#[test]
fn fragment_88_is_refused_by_name() {
    let _one = serial();
    let r = mali_ref::Reference::load("deqp_ctrlres_fs_int_nested_bool");
    match program(&r.vs, &r.fs) {
        Err(e) => assert!(
            e.contains("an integer sum or product GLSL's reassociate_constant reorders (across a grafted local"),
            "fragment.88: another refusal: {e}"
        ),
        Ok(_) => panic!("fragment.88 compiles: pin it against deqp_ctrlres_fs_int_nested_bool instead"),
    }
}
