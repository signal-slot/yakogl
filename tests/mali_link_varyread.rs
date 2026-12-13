// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali link of dEQP-GLES2 random.basic_expression.fragment.49, which
//! failed on the boards with "a Mali link whose stages place a varying at
//! different offsets is not lowered yet" (plan #336, items
//! varyread-link-fix and bx49-fold-fix). The pair is the dEQP shaders
//! verbatim (the host `deqp-gles2` .qpa of
//! `tools/mali/deqp-host-measure.sh`), the reference
//! `tools/mali/testdata/link_varyread_bx49` drawn with
//! `tools/mali/deqp_ref.sh` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`); `tests/mali_ref` does the compare.
//!
//! * `random.basic_expression.fragment.49` (`link_varyread_bx49`): no link
//!   fix exists. Mesa's vertex shader stores `g`, `d`, `e` and `f` (`f` at
//!   12), and its fragment shader loads all four and computes the colour's
//!   x lane, `(2.375 * e) * -0.0`, at run time (`MKVEC.v2i16 r2,
//!   u2.w1.h0, ..` with the half `0x8000`): the -0.0 shares its vec2 with
//!   `f`, so nir_opt_algebraic's `fmul(a, -0.0)` (nsz, nnan) does not match
//!   the pair and the product stays. `program_reads` agrees with Mesa (it
//!   keeps `e`). The fragment walk's constant-product rule (nir_fs.rs
//!   `const_product`, `fmul(#a, fmul(b, #c))`) folded the lane to `2.375 *
//!   -0.0 = 0.0`, a wrong value (Mesa's lane is -0.0 or NaN), dropped the
//!   load of `e` and placed `f` at 8, which the link refused. The rule no
//!   longer folds a product by ±0.0 (plan #336, item bx49-fold-fix); the
//!   kept lane is a product the colour walk does not lower, so the
//!   fragment shader is refused by name ([`BX49_REFUSAL`]): a fragment
//!   lowering of that lane, not a fold, is what byte-equality waits for.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_link_varyread
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

use yakogl::shaderc::online::mali::isa;

/// The fragment refusal of `link_varyread_bx49` once the walk keeps the x
/// lane's product `(2.375 * e) * -0.0` (see the module text): named, where
/// the fold before gave a wrong 0.0 lane and a link refusal.
const BX49_REFUSAL: &str = "a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// The words of `region` in an expect.json.
fn region_words(json: &str, region: &str) -> Vec<u64> {
    let at = json.find(&format!("\"{region}\": {{")).unwrap_or_else(|| panic!("{region}: not in the reference"));
    let rest = &json[at..];
    let w = rest.find("\"words\": [").unwrap_or_else(|| panic!("{region}: no words")) + "\"words\": [".len();
    let list = &rest[w..w + rest[w..].find(']').expect("a closed list")];
    list.split(',')
        .map(|x| x.trim().trim_matches('"'))
        .filter(|x| !x.is_empty())
        .map(|x| u64::from_str_radix(x, 16).unwrap_or_else(|e| panic!("{region}: {x:?}: {e}")))
        .collect()
}

/// The varying loads (`LD_VAR_BUF_IMM`, each with its byte offset) of
/// `words`, in order.
fn varying_loads(words: &[u64]) -> Vec<String> {
    words
        .iter()
        .filter_map(|&w| {
            let mut s = String::new();
            isa::describe_word(w, &mut s).ok()?;
            s.starts_with("LD_VAR_BUF_IMM").then_some(s)
        })
        .collect()
}

/// basic_expression.fragment.49 is refused with the text of
/// [`BX49_REFUSAL`]: the fragment walk keeps the x lane's `(2.375 * e) *
/// -0.0` as Mesa does, and does not lower that lane yet.
#[test]
fn bx49_refusal_pinned() {
    let r = mali_ref::Reference::load("link_varyread_bx49");
    match mali_ref::compile_pair(&r.vs, &r.fs) {
        Ok(_) => panic!("link_varyread_bx49 links: move it to a byte-compare and drop BX49_REFUSAL"),
        Err(e) => assert!(e.ends_with(BX49_REFUSAL), "link_varyread_bx49: another refusal: {e}"),
    }
    /* Mesa's fragment shader loads the four varyings as one vec4 at 0:
     * `e` is in Mesa's layout, between `d` and `f` */
    let theirs = varying_loads(&region_words(&r.json, "fs.fragment"));
    assert_eq!(theirs.len(), 1, "{theirs:#?}");
    assert!(theirs[0].contains(".v4.") && theirs[0].ends_with("index:0x0"), "{theirs:#?}");
}

/// basic_expression.fragment.49 byte-equal to Mesa: waits for a fragment
/// lowering of the kept x lane (see the module text).
#[test]
#[ignore = "the fragment walk does not lower the kept lane (2.375 * e) * -0.0 (BX49_REFUSAL)"]
fn bx49_matches_mesa() {
    mali_ref::assert_matches("link_varyread_bx49");
}
