// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fp16 swizzle forms of contracts C7 and C8 of plan #494's
//! design-halfswap-rest, which need no re-pairing of two conversions'
//! halves (C1's `MKVEC.v2i16`): each a call from the site that refused it
//! as `ColourForm` (tests/mali_deqp_c/mali_deqp_halfswap_rest.rs). C4 (a `mat2`
//! varying's increment or decrement: `MKVEC.v2i16 r0, r0^.h0, r2^.h0` of
//! its two column conversions) needs C1; C5 is the vertex side
//! (docs/notes/mali-fcr4-lowering.md, steps FC-R4e and FC-R4f).

use super::*;

/// C8: the conversion form of a varying's lane read both alone (a
/// [`super::Leaf::Splat`], [`super::Leaf::Mk`]) and as part of its aligned
/// pair ([`super::Leaf::Half`]): `form` the lane's form so far, `pair` this
/// reader's. Mesa's `nir_opt_vectorize` makes the pair one `f2f16` once
/// either reader converts it whole, so the lane alone is that conversion's
/// half ([`super::conv_lane`]), not a conversion of its own
/// (random.basic_expression.combined.16's `vec4(b, a, a, a)`: one
/// `V2F32_TO_V2F16 r0, r0^, r1^`, then `IADD.v2u16 r1, r0.h11, 0x0`;
/// deqp_constres_nsz_basic_expression_fragment_4's `r0.h00` and `r0.h1`
/// of one `V2F32_TO_V2F16 r0, r0^, r1^`).
pub(super) fn lane_form(form: Option<bool>, pair: bool) -> bool {
    form.map_or(pair, |p| p || pair)
}

/// C7: the dividend of [`super::divided_pair`] that is a uniform's two
/// halves in order, or a sum of such pairs (the factored sum of a uniform
/// matrix's columns over a float, [`super::Fs::shared_factor`]): Mesa
/// divides it as the pair it is (matrix.div.uniform_mediump_mat3_float
/// _fragment: `FRCP.f16 r0, u5.w0.h00`, `FADD.v2f16 r1, u2.w0, u2.w1`,
/// `FADD.v2f16 r1, u4.w0, r1^`, then `FMA.v2f16 r1, r0.h00, r1^, 0x0.neg`).
/// A constant dividend is left refused: the walk folds a constant matrix's
/// columns before the divide whether or not Mesa does (const mat3: Mesa
/// folds too, `FMA.v2f16 r1, r0.h00, u2.w1`; const mat4, whose colour
/// swizzles the columns: Mesa multiplies each column and re-pairs the
/// halves, `MKVEC.v2i16 r0, r0^.h0, r2^.h0`), and this site cannot tell
/// the two apart (deqp_halfswap_rest_c7_div_const_*).
pub(super) fn uniform_dividend(pr: &Pairs, n: PairId) -> bool {
    match pr.nodes[n.ix()] {
        P::Leaf(Leaf::Uniform { swz: Swz::H01, .. }) => true,
        P::Op(Alu::Fadd, [a, b, _]) => uniform_dividend(pr, a) && uniform_dividend(pr, b),
        _ => false,
    }
}
