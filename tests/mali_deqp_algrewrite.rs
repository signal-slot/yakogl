// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Byte-compare of the Mali online compiler against the Mesa 26.2.1
//! references `tools/mali/testdata/deqp_res_algebraic_rewrite*` (plan #377,
//! misc shape `algebraic_rewrite`, `docs/notes/mali-deqp-misc.md` section
//! "algebraic_rewrite: the factored column sums"): a matrix times or over a
//! float whose columns are summed into the colour, `fadd(fmul(a, b),
//! fmul(a, c))`, which Mesa factors into `fmul(a, fadd(b, c))`
//! (`nir_opt_algebraic.py:246`) and `Fs::shared_factor` now factors the
//! same way.
//!
//! Two compile byte-equal and run: `const_highp_mat2` (a pan_shc reference,
//! its FAU words the driver fills `null`, compared here as any value) and
//! `mul_uniform_lowp_mat3` (shim). `div_dynamic_lowp_mat2`, the shape's
//! example pair (`tools/mali/testdata/deqp_shapes/misc_algebraic_rewrite.
//! {vert,frag}`), is past the factoring and refused by the colour lanes of
//! the factored product; `refusals_pinned` pins that refusal.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-mali,shaderc-online,no-shader-table --test mali_deqp_algrewrite
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-mali"))]
mod mali_ref;

/// `MaliError::ColourForm`: the colour lanes of a factored product (the
/// next refusal of the 14 dynamic/uniform div and dynamic mul cases).
const COLOUR: &str = "Valhall: a gl_FragColor lane other than the varying's own lane or a constant is not lowered yet";

/// `MaliError::AlgebraicForm`, which no case of the shape may meet again.
const ALGEBRAIC: &str = "a shape Mesa's algebraic rules rewrite without a reference";

/// The `fau` list of `region` in a pan_shc expect.json: `None` for a word
/// the driver fills (pan_shc writes `null`: the viewport and the
/// uniforms), which `mali_ref`'s reader drops, shifting the rest.
fn pan_shc_fau(json: &str, region: &str) -> Vec<Option<u32>> {
    let r = &json[json.find(&format!("\"{region}\"")).unwrap_or_else(|| panic!("no region {region}"))..];
    let f = &r[r.find("\"fau\":").expect("a fau list")..];
    let list = &f[f.find('[').expect("[") + 1..f.find(']').expect("]")];
    list.split(',')
        .map(|w| w.trim())
        .filter(|w| !w.is_empty())
        .map(|w| if w == "null" { None } else { Some(u32::from_str_radix(w.trim_matches('"'), 16).expect("hex")) })
        .collect()
}

/// `mali_ref::differences` of a pan_shc reference: the words and the
/// other facts as they are, each FAU word against the reference's where
/// pan_shc gives one (`null` is the driver's word: any value).
fn pan_shc_differences(name: &str) -> Vec<String> {
    let r = mali_ref::Reference::load(name);
    let pair = mali_ref::compile_pair(&r.vs, &r.fs).unwrap_or_else(|e| panic!("{name}: the pair is refused: {e}"));
    let mut d = Vec::new();
    for line in mali_ref::differences(&r, &pair) {
        let Some((region, rest)) = line.split_once(": FAU words ours [") else {
            d.push(line);
            continue;
        };
        let ours: Vec<u32> = rest[..rest.find(']').expect("]")]
            .split(',')
            .map(|w| u32::from_str_radix(w.trim(), 16).expect("hex"))
            .collect();
        let theirs = pan_shc_fau(&r.json, region);
        let equal = ours.len() >= theirs.len()
            && ours[theirs.len()..].iter().all(|&w| w == 0)
            && theirs.iter().zip(&ours).all(|(t, o)| t.is_none_or(|t| t == *o));
        if !equal {
            d.push(format!("{region}: FAU words ours {ours:08x?}, reference {theirs:08x?}"));
        }
    }
    d
}

/// `matrix.mul.const_highp_mat2_float_fragment` (the pair ref-residue drew
/// from the stale shape example with pan_shc; the same pair as
/// `deqp_misc_constmat_mat2_highp`, drawn on the shim): the constant column
/// sum folded, no factoring left to do.
#[test]
fn const_highp_mat2() {
    let d = pan_shc_differences("deqp_res_algebraic_rewrite");
    assert!(d.is_empty(), "deqp_res_algebraic_rewrite: differs from its reference:\n{}", d.join("\n"));
}

/// `matrix.mul.uniform_lowp_mat3_float_fragment`: the three uniform
/// columns' products by `v_coords` summed, factored twice as Mesa's
/// `fadd(c, fadd(a, b))` (`FADD.v2f16 r1, u2.w0, u2.w1`, `FADD.v2f16 r1,
/// u4.w0, r1^`), then one product. The mediump case is
/// `deqp_irindex_mat3_uniform_conv` (`tests/mali_deqp_irindex.rs`).
#[test]
fn mul_uniform_lowp_mat3() {
    mali_ref::assert_matches("deqp_res_algebraic_rewrite_mul_uniform_lowp_mat3");
}

/// `matrix.div.dynamic_lowp_mat2_float_fragment`, the shape's example
/// (`deqp_shapes/misc_algebraic_rewrite.{vert,frag}`): past
/// `AlgebraicForm` (`res[0][1] + res[1][1]` factored), refused at the
/// colour lanes of the factored product (`ColourForm`, no item yet).
#[test]
#[ignore = "refused: ColourForm, the colour lanes of a factored product; pinned by refusals_pinned"]
fn div_dynamic_lowp_mat2() {
    mali_ref::assert_matches("deqp_res_algebraic_rewrite_div_dynamic_lowp_mat2");
}

/// Every ignored reference's whole refusal, and the shape pair's, which
/// is the same program as `div_dynamic_lowp_mat2`'s reference.
#[test]
fn refusals_pinned() {
    let shape = mali_ref::compile_pair(
        include_str!("../tools/mali/testdata/deqp_shapes/misc_algebraic_rewrite.vert"),
        include_str!("../tools/mali/testdata/deqp_shapes/misc_algebraic_rewrite.frag"),
    );
    let r = mali_ref::Reference::load("deqp_res_algebraic_rewrite_div_dynamic_lowp_mat2");
    for (name, got) in
        [("misc_algebraic_rewrite", shape), ("div_dynamic_lowp_mat2", mali_ref::compile_pair(&r.vs, &r.fs))]
    {
        match got {
            Ok(_) => panic!("{name}: now compiles; un-ignore div_dynamic_lowp_mat2 if it is byte-equal"),
            Err(e) => {
                assert!(!e.contains(ALGEBRAIC), "{name}: refused by the factoring again: {e}");
                assert_eq!(e, COLOUR, "{name}: the refusal moved");
            }
        }
    }
}
