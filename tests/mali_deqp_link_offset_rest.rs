// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Mali link of three dEQP-GLES2 programs refused with "a Mali link
//! whose stages place a varying at different offsets is not lowered yet"
//! (plan #494, item nc-link-offset; tipmeasure-s3d's NC-LINK-OFFSET). The
//! pairs are the dEQP shaders verbatim (the host `deqp-gles2` .qpa of
//! `tools/mali/deqp-host-measure.sh --cases`, built with the boards' FMA
//! contraction), the references `tools/mali/testdata/deqp_linkoff_*` drawn
//! with `tools/mali/deqp_ref.sh ... --instrument shim` (Mesa 26.2.1's G610
//! drm-shim, `--uniform-values`).
//!
//! In each the fragment record read what Mesa's fragment shader reads, but
//! the program's vertex shader (built for the link's reads, mod.rs
//! `program_reads`) stored a varying Mesa's pre-link passes had dropped, so
//! the slots moved:
//!
//! * `random.basic_expression.fragment.75` (`deqp_linkoff_basic75`): `a =
//!   float(0.75) + d - .. * a` stands after the colour's read of `a`; the
//!   one later load of `a` is in an expression statement nothing reads.
//!   `nir_lower_vars_to_ssa` gives the store no use and `nir_opt_dce` drops
//!   it with its load of `d`: Mesa's vertex shader stores `h` alone, at 0.
//!   The link's liveness now takes a store after every LIVE load of its
//!   local (in no loop) as reading nothing (mod.rs
//!   `stored_after_live_loads`). Mesa's program to the byte, both stages.
//! * `random.conditionals.fragment.12` (`deqp_linkoff_cond12`): the colour
//!   is stored (`i * ..`), then an `if` whose two sides store it again (the
//!   `else if` of a constant false condition removed). Mesa's phi leaves
//!   the first store no use: `i` is no varying, `b` sits at 0. An `if` both
//!   of whose sides replace the colour's local now replaces it
//!   (`replaced_across_ifs`). The program links, `b` at Mesa's offset in
//!   both stages. It is not Mesa's to the byte yet, for fragment-walk
//!   reasons outside the link: Mesa keeps `b.z` alone (the colour is a
//!   32-bit select, so lower_precision does not convert `b` whole) where
//!   ours stores and loads `b` whole (nir_fs layout.rs `kept_whole`), and
//!   it builds the fp16 constant pairs with `IADD_IMM` where ours reads
//!   them from FAU words.
//! * `random.conditionals.fragment.63` (`deqp_linkoff_cond63`): still
//!   refused at the link. Mesa's vertex shader stores `a`, `b`, `k` (0, 4,
//!   8) and its fragment shader loads the three as one `.v3`, `a` unused
//!   (the colour's `e.w * a`, `e.w` 0.0, is a lane of a vec4 product at
//!   link, folded later). Two causes remain: the link's liveness keeps `g`,
//!   read only by lanes of `bvec4(0, 0.0, i, g).y` and `vec4(h, g, a,
//!   f).x` that nothing takes (a value-level liveness, not a lane one), and
//!   the fragment walk folds `0.0 * a` and loads no `a` (its record lays
//!   `b` at 0, `k` at 4). The shader NIR path (feature `mali-shader-nir`)
//!   takes the pair as Mesa's pipeline does and gives Mesa's program to the
//!   byte, both stages: with the feature it is pinned byte-equal, without
//!   it the old walks' refusal stays pinned.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_link_offset_rest
//! ```
//!
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir
//! gate: test host-test,gpu-mali,shaderc-online,no-shader-table,mali-old-walks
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

/// The byte offsets (`index`) of the varying loads (`LD_VAR_BUF_IMM`) of
/// `words`, in order.
fn load_offsets(words: &[u64]) -> Vec<String> {
    words
        .iter()
        .filter_map(|&w| {
            let mut s = String::new();
            isa::describe_word(w, &mut s).ok()?;
            s.starts_with("LD_VAR_BUF_IMM").then(|| s.rsplit_once("index:").map(|(_, i)| i.to_string()))?
        })
        .collect()
}

/// basic_expression.fragment.75 is byte-equal, conditionals.fragment.12
/// links, conditionals.fragment.63 is refused as a gap (the module text).
#[test]
fn contract() {
    mali_ref::assert_contract("deqp_linkoff_", &["basic75"], &["cond12"]);
}

/// conditionals.fragment.12's fragment shader loads its one varying at
/// Mesa's offset: `i` is gone from the vertex shader, `b` is at 0.
#[test]
fn cond12_loads_at_mesa_s_offset() {
    let r = mali_ref::Reference::load("deqp_linkoff_cond12");
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("deqp_linkoff_cond12: refused: {e}"));
    let theirs = load_offsets(&region_words(&r.json, "fs.fragment"));
    assert_eq!(theirs, ["0x0"], "Mesa loads `b` at 0");
    assert_eq!(load_offsets(&pair.fs.code), theirs, "the fragment shader's varying offsets");
}

/// conditionals.fragment.63 is refused at the link, naming `b`, on the old
/// walks alone.
#[cfg(not(mali_snir))]
#[test]
fn cond63_is_refused_at_the_link() {
    let r = mali_ref::Reference::load("deqp_linkoff_cond63");
    mali_ref::assert_refused(&r.vs, &r.fs, "a varying at different offsets is not lowered yet ('b')");
}

/// conditionals.fragment.63 on the shader NIR path: Mesa's program to the
/// byte (`a`, `b`, `k` at 0, 4, 8, loaded as one `.v3`).
#[cfg(mali_snir)]
#[test]
fn cond63_matches_on_the_shader_nir_path() {
    mali_ref::assert_matches("deqp_linkoff_cond63");
}
