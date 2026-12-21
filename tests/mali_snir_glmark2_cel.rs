// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2-es2's `shading:shading=cel` program (glmark2 data/shaders
//! light-phong.vert and light-cel.frag, the reference `deqp_glcel_cel`,
//! tools/mali/testdata/deqp_glcel_cel.expect.json, Mesa 26.2.1's words)
//! links on the Mali's shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251,
//! docs/notes/mali-shader-nir.md). The old walk refuses its fragment
//! shader at link (`MaliError::FsOperandForm`, the cel scene's "set up
//! failed" on the OK3572-C); the path refused it before the walks ran, at
//! two steps of the translation (src/shaderc/online/nir/from_ir/):
//!
//! - the vertex shader's `normalize(vec3(NormalMatrix * vec4(normal,
//!   1.0)))`: a matrix product that is a built-in's argument, whose vector
//!   each column's term reads ("a built-in's argument with a shared
//!   value"). GLSL clones the argument at each read of the parameter
//!   (opt_function_inlining.cpp:102-125, :159) and flattens each product
//!   ahead of the statement (lower_mat_op_to_vec.cpp:96), copies
//!   nir_opt_cse makes one; call.rs `mark_arg` now stops at the product,
//!   matrix.rs `mat_vec_chains` flattens it ahead of the statement, and
//!   each copy reads its flattening_tmp.
//! - the fragment shader's `dot(V, N) < mix(t.x, t.y, maxNdotL)`: a
//!   built-in's call inside an `if`'s condition, whose `<name>_retval`
//!   statement GLSL keeps ahead of the `if` (opt_tree_grafting.cpp
//!   :243-253). Its calls come before the condition's other values, as
//!   the translation makes them, so cond_calls.rs takes them out of the
//!   refusal.
//!
//! The test compiles the pair through the path and through the product
//! (the GL core's compile and link, `mali_ref::outcome`) and asserts both
//! link to Mesa's words, the path's in every region but the FAU words
//! (the product's record fills those), the product's in every region.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_glmark2_cel
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// glmark2's shading cel program pair.
const CEL: &str = "deqp_glcel_cel";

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

#[test]
fn the_cel_pair_links_on_the_path_to_mesa_s_words() {
    let _one = serial();
    let r = mali_ref::Reference::load(CEL);
    let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{CEL}: the path refuses: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
    assert!(d.is_empty(), "{CEL}: the path differs:\n  {}", d.join("\n  "));
}

#[test]
fn the_cel_pair_links_in_the_product_to_mesa_s_words() {
    let _one = serial();
    match mali_ref::outcome(CEL) {
        Ok(d) => assert!(d.is_empty(), "{CEL}: the product differs:\n  {}", d.join("\n  ")),
        Err(e) => panic!("{CEL}: the product refuses: {e}"),
    }
}
