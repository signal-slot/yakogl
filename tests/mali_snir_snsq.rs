// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `deqp_snsq_*` references (tools/mali/testdata/<name>.expect.json,
//! Mesa 26.2.1's words) on the Mali's shader NIR path (feature
//! `mali-shader-nir`, src/shaderc/online/nir/, issue #11251,
//! docs/notes/mali-shader-nir.md).
//!
//! snsite-q measured the path refusing each of them at glsl_const.rs
//! `reassociation`, "a constant expression that is no literal in a sum or
//! product with a constant (GLSL's reassociate_constant moves it;
//! glsl::passes_nir moves literals only)". Nine of the ten give Mesa's
//! words at the tip the test was written on (`reassociated` makes the
//! constant expression GLSL's walk meets a literal). The tenth,
//! random.all_features.fragment.82, has `-66.875 * d * -1.0`: two
//! negated literals, constant expressions to GLSL, which swaps them
//! (`(-66.875 * -1.0) * d`). `reassociated` now makes a read-once negated
//! literal for the operand its literal first, at either precision (a
//! negation rounds nothing), so the rule beside a literal takes the other.
//! [`no_reference_is_refused_as_a_hidden_constant_expression`] holds the
//! site lowered for all ten.
//!
//! - [`LOWERED`]: the path compiles the program to Mesa's words, and the
//!   product (the GL core's compile and link, `mali_ref::outcome`) is
//!   byte-equal to the reference in every region, the FAU words included.
//! - [`REFUSED`]: the path refuses the program at a later site of its own
//!   (the reason), or, when it compiles the program, gives Mesa's words;
//!   the product refuses it at the gap it names, or, with no gap named,
//!   gives Mesa's words.
//!
//! ```text
//! cargo test --no-default-features \
//!     --features host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir --test mali_snir_snsq
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali", feature = "mali-shader-nir"))]
mod mali_ref;

use yakogl::shaderc::online::mali::snir::{product, PassError};

/// The refusal of the site these references were made for.
const SITE: &str = "a constant expression that is no literal in a sum or product with a constant";

/// The programs the path compiles to Mesa's words, in the product too.
const LOWERED: &[&str] = &[
    "deqp_snsq_allf_f14",
    "deqp_snsq_allf_f28",
    "deqp_snsq_allf_f55",
    "deqp_snsq_allf_f80",
    "deqp_snsq_basic_c39",
    "deqp_snsq_basic_c5",
    "deqp_snsq_cmp_f5",
    "deqp_snsq_scconv_c5",
    "deqp_snsq_scconv_f5",
];

/// A program the path still refuses past this site: its name, the path's
/// refusal when the test was written (a site of its own), and the
/// product's gap (`None`: the product gives Mesa's words).
struct Refused {
    name: &'static str,
    path: &'static str,
    product: Option<&'static str>,
}

/// The product's gap (the old walk's) of the program it still refuses.
const CONTROL_FLOW: &str = "control flow (if, a loop, a return before the end)";

/// The programs the path still refuses, each at a later site of its own.
const REFUSED: &[Refused] = &[
    /* past this site (`-66.875 * d * -1.0`, a negated literal for the
     * operand, glsl_const.rs `reassociated`): Valhall selection refuses
     * the rebalanced `int(k) * k * c * ivec4(d, d, 10, 1).w` */
    Refused {
        name: "deqp_snsq_allf_f82",
        path: "three or more additions or multiplications in a chain",
        product: Some(CONTROL_FLOW),
    },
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

/// The path's differences from the reference: every one but the FAU
/// words, which the product's record fills after the path.
fn path_differences(name: &str) -> Result<Vec<String>, String> {
    let r = mali_ref::Reference::load(name);
    let pair = program(&r.vs, &r.fs)?;
    Ok(mali_ref::differences(&r, &pair).into_iter().filter(|d| !d.contains(": FAU words ours")).collect())
}

/// The compiler's scratch and record cache are process-wide; the harness
/// runs tests on threads.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|p| p.into_inner())
}

/// Every reference of the file, the lowered and the refused.
fn every_name() -> impl Iterator<Item = &'static str> {
    LOWERED.iter().copied().chain(REFUSED.iter().map(|r| r.name))
}

#[test]
fn each_lowered_pair_is_mesa_s_words_on_the_path_and_in_the_product() {
    let _one = serial();
    let mut bad = Vec::new();
    for &name in LOWERED {
        match path_differences(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the path differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the path refuses: {e}")),
        }
        match mali_ref::outcome(name) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
            Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn each_refused_pair_stays_at_a_site_of_its_own_or_gives_mesa_s_words() {
    let _one = serial();
    let mut bad = Vec::new();
    for r in REFUSED {
        let name = r.name;
        match r.product {
            Some(gap) => {
                if let Some(m) = mali_ref::refusal_change(name, gap) {
                    bad.push(m);
                }
            }
            None => match mali_ref::outcome(name) {
                Ok(d) if d.is_empty() => {}
                Ok(d) => bad.push(format!("{name}: the product differs:\n  {}", d.join("\n  "))),
                Err(e) => bad.push(format!("{name}: the product refuses: {e}")),
            },
        }
        match path_differences(name) {
            Err(e) if e.contains(r.path) => println!("{name}: the path refuses: {e}"),
            Err(e) => println!("{name}: the path refuses at another site than {:?}: {e}", r.path),
            Ok(d) if d.is_empty() => println!("{name}: the path gives Mesa's words now; move it to LOWERED"),
            Ok(d) => bad.push(format!("{name}: the path compiles it, not to Mesa's words:\n  {}", d.join("\n  "))),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The site stays lowered: no stage of any reference is refused as a
/// constant expression that is no literal in a sum or product.
#[test]
fn no_reference_is_refused_as_a_hidden_constant_expression() {
    let _one = serial();
    let mut bad = Vec::new();
    for name in every_name() {
        let r = mali_ref::Reference::load(name);
        if let Err(e) = program(&r.vs, &r.fs) {
            if e.contains(SITE) {
                bad.push(format!("{name}: {e}"));
            }
        }
    }
    assert!(bad.is_empty(), "refused at the glsl_const.rs reassociation site:\n{}", bad.join("\n"));
}

/// The tables name every `deqp_snsq_*` reference on disk, once.
#[test]
fn the_tables_name_every_reference_once() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tools/mali/testdata");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|f| f.strip_suffix(".expect.json").map(str::to_string))
        .filter(|n| n.starts_with("deqp_snsq_"))
        .collect();
    on_disk.sort();
    let mut named: Vec<String> = every_name().map(str::to_string).collect();
    named.sort();
    assert_eq!(named, on_disk, "LOWERED and REFUSED name each deqp_snsq_* reference once");
}
