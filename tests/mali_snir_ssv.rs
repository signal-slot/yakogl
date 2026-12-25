// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! dEQP-GLES2 `uniform_api.random.29` on the Mali's shader NIR path
//! (feature `mali-shader-nir`, issue #11251, docs/notes/mali-shader-nir.md;
//! plan #494's cause SSV, issue #27010).
//!
//! Its two stages read `uniform structType0 u_var1[5]`, an array of
//! structures that holds samplers (`m2.m0.m3`, `m2.m1.m1`) beside values of
//! the uniform block, at elements 1 and 3. The path refused it as "an
//! array of structures holding a sampler and a value of the uniform block"
//! (from_ir/tex.rs `member_of`, lower_samplers.rs `opaque_indices`). Mesa
//! keeps the structure array one variable through the link:
//! `update_array_sizes` shrinks it to the last element read (`u_var1[4]`),
//! `get_next_index` gives each sampler member one index per element of
//! that size at its first meeting (`m2.m0.m3` 0-3, `m2.m1.m1` 4-7), and
//! `gl_nir_lower_samplers_as_deref` splits the read member out as
//! `lower@u_var1.m2.m0.m3`, a `sampler2D[4]` at the member's first index.
//! The path now does the same: the translation's split variable over the
//! structures, the link resizing it with its structure array
//! (link_uniforms.rs `update_array_sizes`), and `opaque_indices` numbering
//! the array of structures per element.
//!
//! The pin: the path gives Mesa's words in every region (the FAU words
//! are the record's, filled after the path), and so does the product (the
//! GL core's compile and link) with the FAU words, its struct members set
//! as gl_ref.py sets them (`differences_members_but_cap` with
//! `members_set`: the reference was drawn with `--uniform-values`, and
//! tests/mali_ref `STRUCT_VALUES` does not list it).
//!
//! The reference `deqp_snir_s1bcd_c_rnd29` (tools/mali/testdata/, Mesa
//! 26.2.1's G610 drm-shim, `--uniform-values`) was drawn for
//! tests/mali_snir_s1_bcd.rs; this item drew it again with
//! `tools/mali/deqp_ref.sh <vert> <frag> <prefix> --instrument shim` and got
//! the same regions. `shaders.struct.uniform.sampler_array_fragment`, the
//! other program of the cause, is pinned in tests/mali_snir_snsa.rs.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_ssv
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// `uniform_api.random.29`'s reference.
const RANDOM_29: &str = "deqp_snir_s1bcd_c_rnd29";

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
fn random_29_is_mesa_s_words_on_the_path() {
    let _one = serial();
    let r = mali_ref::Reference::load(RANDOM_29);
    let pair = program(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{RANDOM_29}: the path refuses: {e}"));
    let d: Vec<String> =
        mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect();
    assert!(d.is_empty(), "{RANDOM_29}: the path differs:\n  {}", d.join("\n  "));
}

#[test]
fn random_29_is_mesa_s_words_in_the_product() {
    let _one = serial();
    let r = mali_ref::Reference::load(RANDOM_29);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{RANDOM_29}: the product refuses: {e}"));
    let d = mali_ref::differences_members_but_cap(&r, &pair, true);
    assert!(d.is_empty(), "{RANDOM_29}: the product differs:\n  {}", d.join("\n  "));
}
