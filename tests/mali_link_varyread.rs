// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali link of two dEQP-GLES2 programs that failed on the boards with
//! "a Mali link whose stages place a varying at different offsets is not
//! lowered yet" (plan #336, items varyread-link-fix and bx49-fold-fix). The
//! pairs are the dEQP shaders verbatim (the host `deqp-gles2` .qpa of
//! `tools/mali/deqp-host-measure.sh`), the references
//! `tools/mali/testdata/link_varyread_*` drawn with
//! `tools/mali/deqp_ref.sh` (Mesa 26.2.1's G610 drm-shim,
//! `--uniform-values`); `tests/mali_ref` does the compare.
//!
//! * `random.conditionals.fragment.2` (`link_varyread_cond2`): the colour
//!   is stored three times, the second inside an `if` (`gl_FragColor =
//!   gl_FragColor.wzxy * j`), the last, `vec4(f, e, d, c) * b + (a)`, after
//!   it and whole. Mesa's `nir_lower_vars_to_ssa` leaves the first two
//!   stores no use, and `nir_opt_dce` drops them and their loads of `p` and
//!   `j` before the link: its vertex shader stores `b` and `k` alone (`b`
//!   at 0, `k` at 16). The link's liveness kept both stores (a store and its
//!   replacement in one list only), so the vertex shader stored `p` and `j`
//!   too. Fixed (mod.rs `replaced_across_ifs`): the program links and is
//!   Mesa's to the byte, both stages.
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
//!   load of `e` and placed `f` at 8, which the link refused. Plan #336's
//!   bx49-fold-fix kept the product instead, a lane the colour walk does
//!   not lower, and refused the fragment shader by name, which refused
//!   three programs that had compiled (tests/mali_ba65_regress.rs). Since
//!   plan #494's fix-ba65-regress the rule folds the lane to the constant
//!   again, `-0.0`, and keeps the lanes of `b` read (`Fs::zero_kept`): `e`
//!   is laid out between `d` and `f` as in Mesa's link, the four loaded as
//!   one vec4 at 0, and the program links. It is not byte-equal: Mesa
//!   computes `vec2(2.375 * e, 4.0 * d) * vec2(-0.0, f)` in one pair, the
//!   walk builds the y lane alone beside the constant x; a fragment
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

/// conditionals.fragment.2 links, byte-equal to Mesa: its vertex shader
/// stores `b` and `k` alone (no `p` or `j`) and its fragment shader loads
/// `k` at 16 and `b` at 0.
#[test]
fn cond2_matches_mesa() {
    let r = mali_ref::Reference::load("link_varyread_cond2");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("link_varyread_cond2: refused: {e}"));
    let theirs = varying_loads(&region_words(&r.json, "fs.fragment"));
    assert_eq!(theirs.len(), 2, "link_varyread_cond2: `k` and `b`: {theirs:#?}");
    assert_eq!(varying_loads(&pair.fs.code), theirs, "link_varyread_cond2: the fragment shader's varying loads");
    mali_ref::assert_matches("link_varyread_cond2");
}

/// basic_expression.fragment.49 links: the fragment shader loads the four
/// varyings as one vec4 at 0, as Mesa's does (`e` in Mesa's layout,
/// between `d` and `f`), and the program differs from Mesa's only in the
/// x lane's pair (see the module text).
#[test]
fn bx49_links_with_mesa_s_load() {
    let r = mali_ref::Reference::load("link_varyread_bx49");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("link_varyread_bx49: refused: {e}"));
    let theirs = varying_loads(&region_words(&r.json, "fs.fragment"));
    assert_eq!(theirs.len(), 1, "{theirs:#?}");
    assert!(theirs[0].contains(".v4.") && theirs[0].ends_with("index:0x0"), "{theirs:#?}");
    assert_eq!(varying_loads(&pair.fs.code), theirs, "link_varyread_bx49: another varying load than Mesa's");
    assert!(
        !mali_ref::differences(&r, &pair).is_empty(),
        "link_varyread_bx49 is byte-equal: remove bx49_matches_mesa's ignore"
    );
}

/// basic_expression.fragment.49 byte-equal to Mesa: waits for a fragment
/// lowering of the kept x lane (see the module text).
#[test]
#[ignore = "the walk folds the x lane (2.375 * e) * -0.0 to -0.0, Mesa keeps it in the pair's product"]
fn bx49_matches_mesa() {
    mali_ref::assert_matches("link_varyread_bx49");
}
