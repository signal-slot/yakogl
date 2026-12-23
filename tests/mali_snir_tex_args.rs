// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The texture look-up arguments of plan #494's gles2-triage group O11
//! (C-TEX-ARGS) on the Mali shader NIR path (feature `mali-shader-nir`,
//! src/shaderc/online/mali/snir/, issue #11251, docs/notes/mali-shader-nir.md):
//! the OK3572-C dEQP-GLES2 `shaders.random` cases of the group, refused at
//! origin/main 5e05e7b79 in nir/search.rs, nir/from_ir/tex.rs and
//! nir/from_ir/statements.rs. Plan #494 item snir-tex-args.
//!
//! - A look-up's argument that is a constant expression but no literal
//!   (all_features.fragment.34, .59, .76, texture.fragment.62): GLSL makes
//!   it its constant (`process_parameters`, ast_function.cpp:60-64);
//!   nir/glsl_const.rs `fold` now does so for a look-up as for a call.
//! - A projective look-up whose argument names the divisor's lane at both
//!   z and w (`texture2DProj(s, k.grb, bias)`, `exp2(..).xyz`;
//!   all_features.fragment.17, .43): the IR does not keep `P`'s width
//!   (`P.xyz` and `P.xyzz` are one read), and no word depends on it
//!   (from_ir/tex.rs `projective_width`): taken as a vec3.
//! - A lone mediump varying as a look-up's bias (`float(p)`,
//!   texture.fragment.41): the look-up reads its arguments at 32 bits and
//!   lower_precision does not lower a lone dereference, so the read is a
//!   32-bit one (from_ir/statements.rs `lone_medium_reads`).
//! - A texture source used only as float (search.rs `only_used_as_float`
//!   through a `nir_tex_instr`, nir_search_helpers.h:534-548) was already
//!   on main: all_features.fragment.56, .73 and .88 give Mesa's words
//!   without this item's change.
//!
//! Each entry is the dEQP pair as the boards' dEQP writes it (the host's
//! random shader generator built with the boards' FMA contraction,
//! tools/mali/selftest-host-rsg-fma.sh) with Mesa 26.2.1's words drawn by
//! `tools/mali/deqp_ref.sh --instrument shim` as
//! `tools/mali/testdata/deqp_snir_texarg_*`. The path, reached through
//! `snir::product::compile_program`, must give those words byte for byte,
//! and so must the product. The FAU words are the product's record's, made
//! after the path, so the path's are not compared (as
//! tests/mali_snir_reassoc.rs).
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_tex_args
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

const PREFIX: &str = "deqp_snir_texarg_";

/// The programs the path and the product compile to Mesa's words, without
/// the prefix (`rnd_<group>_fragment_<seed>`: the case
/// `shaders.random.<group>.fragment.<seed>`).
const EQUAL: &[&str] = &[
    "rnd_all_features_fragment_17",
    "rnd_all_features_fragment_34",
    "rnd_all_features_fragment_43",
    "rnd_all_features_fragment_56",
    "rnd_all_features_fragment_59",
    "rnd_all_features_fragment_73",
    "rnd_all_features_fragment_76",
    "rnd_all_features_fragment_88",
    "rnd_texture_fragment_41",
    "rnd_texture_fragment_62",
];

/// The programs the path compiles to other words than Mesa's, each with
/// the region that differs first. all_features.fragment.20: the halves of
/// one V2F32_TO_V2F16 of two varying lanes in the other order, which Mesa
/// reads back through a `.h10` swizzle in the FMA.v2f16 of `exp(vec3(k, j,
/// c)).g`; not a look-up's argument, and so before this item.
const DIFFERS: &[(&str, &str)] = &[("rnd_all_features_fragment_20", "fs.fragment")];

/// The programs the path still refuses, each with its stop: none.
const REFUSED: &[(&str, &str)] = &[];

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

/// The path's differences from Mesa's words, the FAU words left out.
fn path_differences(r: &mali_ref::Reference, pair: &mali_ref::Pair) -> Vec<String> {
    mali_ref::differences(r, pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect()
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Every `deqp_snir_texarg_*` reference is listed once.
#[test]
fn every_reference_is_listed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| Some(n.strip_prefix(PREFIX)?.strip_suffix(".expect.json")?.to_string()))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = EQUAL
        .iter()
        .copied()
        .chain(DIFFERS.iter().map(|(n, _)| *n))
        .chain(REFUSED.iter().map(|(n, _)| *n))
        .map(str::to_string)
        .collect();
    listed.sort();
    assert_eq!(listed, on_disk, "the lists and the references differ");
}

#[test]
fn equal_programs_are_mesa_s_words_on_the_path() {
    let _one = serial();
    let mut bad = Vec::new();
    for n in EQUAL {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
            Ok(pair) => {
                let d = path_differences(&r, &pair);
                if !d.is_empty() {
                    bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  ")));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn equal_programs_are_mesa_s_words_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for n in EQUAL {
        let name = format!("{PREFIX}{n}");
        match mali_ref::outcome(&name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn differing_programs_still_differ_where_named() {
    let _one = serial();
    for (n, region) in DIFFERS {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) => panic!("{name}: the path refuses: {e}"),
            Ok(pair) => {
                let d = path_differences(&r, &pair);
                assert!(!d.is_empty(), "{name} gives Mesa's words: move it to EQUAL");
                assert!(d[0].starts_with(region), "{name}: another difference first: {}", d[0]);
            }
        }
    }
}

#[test]
fn refused_programs_stop_by_name() {
    let _one = serial();
    for (n, stop) in REFUSED {
        let name = format!("{PREFIX}{n}");
        let r = mali_ref::Reference::load(&name);
        match program(&r.vs, &r.fs) {
            Err(e) => assert!(e.contains(stop), "{name}: another refusal: {e}"),
            Ok(_) => panic!("{name} compiles: list it as equal or with its new stop"),
        }
    }
}
