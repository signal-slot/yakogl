// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Which 16-bit form builds an ALU operation of the vertex walk.
//!
//! Several forms can draw one operation: a product of two 16-bit lanes is
//! [`vs_alu16`]'s, and also [`vs_alu16u`]'s, whose operands may be 16-bit
//! lanes too. [`FORMS`] is the one place that decides between them. Each
//! entry is a claim, which says whether the operation is its form's and
//! changes nothing, and the [`Scope`] of what the claim looks at. The claim
//! of the narrowest scope takes the operation, wherever its entry stands in
//! the table; an operation no entry claims is the fp32 walk's
//! ([`walk`](super::walk)).
//!
//! A new form is a claim, an entry with its scope and an arm of [`build`].
//! It names no other form: what it must leave to a narrower one, the scopes
//! say. Two claims of one scope never take the same operation.

use super::ceilsign16::vs_ceilsign16;
use super::kernel16::vs_exp_product;
use super::*;

/// What a claim looks at to take an operation, the narrowest first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// The operation has no Mesa reference in any form: refused by name.
    Refused,
    /// What reads the result.
    Reader,
    /// A property of the whole shader ([`Nir::chain16`], [`Nir::chain16v`]),
    /// which changes how Mesa builds every such operation in it.
    Shader,
    /// The operands are 16-bit lanes already.
    Lanes,
    /// An operand is an attribute's load, narrowed where it is read.
    Load,
    /// An operand is an fp16 uniform.
    Uniform,
}

const SCOPES: [Scope; 6] = [Scope::Refused, Scope::Reader, Scope::Shader, Scope::Lanes, Scope::Load, Scope::Uniform];

/// A form, with what its claim found out and its builder needs.
enum Form {
    NegLiteral,
    ExpProduct,
    F2iSum(u16, u8, u32),
    Chain,
    VecChain,
    VecChainSelect,
    VecChainIndex([ir::Src; 4], usize),
    Pairs,
    KeptCompare([Val; 2]),
    Abs,
    Fract,
    CeilSign,
    InputProduct(usize),
    Uniform,
}

/// An ALU operation of the walk.
pub(super) struct AluSite {
    pub(super) id: ValueId,
    pub(super) a: AluOp,
    pub(super) s: [ir::Src; 3],
    pub(super) width: usize,
    /// It stands in a kept loop.
    pub(super) kept: bool,
}

/// A mediump [`AluSite`] and what the walk has built so far.
struct Ask<'a, 'n, 'm, 'w> {
    vs: &'a Nir<'n>,
    m: &'a Module<'m>,
    w: &'a Walk<'w>,
    at: &'a AluSite,
    medium: bool,
}

type Claim = fn(&Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError>;

/// In the order of their names: the scope decides, not the place.
const FORMS: &[(Scope, Claim)] = &[
    (Scope::Lanes, abs),
    (Scope::Lanes, ceil_sign),
    (Scope::Shader, chain),
    (Scope::Reader, exp_product),
    (Scope::Reader, f2i_sum),
    (Scope::Lanes, fract),
    (Scope::Load, input_product),
    (Scope::Lanes, kept_compare),
    (Scope::Refused, neg_literal),
    (Scope::Lanes, pairs),
    (Scope::Uniform, uniform),
    (Scope::Shader, vec_chain),
    (Scope::Shader, vec_chain_index),
    (Scope::Shader, vec_chain_select),
];

/// The form of the operation `q`, None for the fp32 walk's.
fn form_of(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    for scope in SCOPES {
        let mut claims = FORMS.iter().filter(|(s, _)| *s == scope).map(|(_, claim)| claim);
        while let Some(claim) = claims.next() {
            if let Some(form) = claim(q)? {
                debug_assert!(
                    claims.all(|other| !matches!(other(q), Ok(Some(_)))),
                    "two forms of one scope claim {:?}",
                    q.at.a
                );
                return Ok(Some(form));
            }
        }
    }
    Ok(None)
}

/// Builds the ALU operation `at` at 16 bits into `out` when it is one of
/// [`FORMS`]; false, and nothing built, when it is the fp32 walk's.
pub(super) fn vs_form16(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    at: &AluSite,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    let medium = vs_class_of(vs, m, at.id)? == Prec::Medium;
    let Some(form) = form_of(&Ask { vs, m, w, at, medium })? else { return Ok(false) };
    build(vs, m, w, at, form, out)
}

/// `form`'s words for the operation `at`.
fn build(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    at: &AluSite,
    form: Form,
    out: &mut [Val; 4],
) -> Result<bool, MaliError> {
    let AluSite { id, a, s, width, .. } = at;
    let (a, width) = (*a, *width);
    match form {
        Form::NegLiteral => return Err(MaliError::ArithConstant),
        /* the walk makes the product at 32 bits and the kernel above it
         * takes it ([`vs_kernel16`]) */
        Form::ExpProduct => return Ok(false),
        Form::F2iSum(n, c, k) => {
            let x = vs_narrow_input(vs, n, c)?;
            let k = Val::Const(u32::from(crate::shaderc::online::mesa_fold::f32_to_f16(f32::from_bits(k))));
            out[0] = Val::Lane(vs_node16w(vs, Alu::Fadd, [x, k, Val::Undef], 1)?, 0);
        }
        Form::Chain => out[0] = vs_chain16(vs, a, [lane(w, s[0], 0), lane(w, s[1], 0)])?,
        Form::VecChain => {
            let mut x = [[Val::Undef; 4]; 2];
            for (xk, &sk) in x.iter_mut().zip(s.iter()) {
                for (i, l) in xk.iter_mut().enumerate().take(width) {
                    *l = lane(w, sk, i);
                }
            }
            vs_vchain16(vs, a, &x, width, out)?;
            vs.vchain_built = true;
        }
        Form::VecChainSelect => {
            vs_vchain16_select(vs, w, s, width, out)?;
            vs.vchain_built = true;
        }
        Form::VecChainIndex(ent, n) => {
            let Some(&IrOp::Alu(AluOp::Ieq, [i, ..])) = m.def(s[0].val) else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            vs_vchain16_index(vs, w, i, &ent[..n], width, out)?;
            vs.vchain_built = true;
        }
        Form::Pairs => vs_alu16(vs, a, m, w, s, width, id.0 as usize, out)?,
        Form::KeptCompare([x, y]) => {
            let nd = NirNode { kind: Kind::Alu(Alu::Fcmp(Cmpf::Lt)), src: [x, y, Val::Undef], bits: 16, width: 1 };
            out[0] = Val::Lane(vs.push_node(nd)?, 0);
        }
        Form::Abs => vs_fabs16(vs, m, w, s, width, out)?,
        Form::Fract => vs_ffract16(vs, m, w, s, width, out)?,
        Form::CeilSign => return vs_ceilsign16(vs, m, w, a, s, width, id.0, out),
        Form::InputProduct(k) => {
            /* a float local's one lane, repeated as the front end repeats
             * it ([`vs_fmul16_width`]) */
            let lanes = vs_fmul16_width(m, w, s, k, width, *id);
            vs_fmul16_input(vs, w, s, k, lanes, out)?;
            if lanes == 1 {
                let x = out[0];
                out[1..width].fill(x);
            }
        }
        Form::Uniform => {
            if a == AluOp::Fmul && is_attr_vec_mat_term(m, a, s) {
                vs_mat16_inputs(vs, m, s)?;
            }
            vs_alu16u(vs, a, m, w, s, width, out)?;
        }
    }
    Ok(true)
}

fn product_or_sum(a: AluOp) -> bool {
    matches!(a, AluOp::Fmul | AluOp::Fadd)
}

/// A negated literal glsl.rs leaves to the walk, read by more than one
/// product (`-2.0 * a` of a matrix), in any form but [`pairs`]' (a mat3's
/// or mat4's column, a highp one): Mesa's `fneg(fadd(a, a))` has no
/// reference there (deqp_cfold3_fn_datatypes_mat3_vs,
/// deqp_arithconst2_negmat4_vs).
fn neg_literal(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    if q.at.a != AluOp::Fmul || !neg_literal_operand(q.m, &q.at.s) || pairs(q)?.is_some() {
        return Ok(None);
    }
    Ok(Some(Form::NegLiteral))
}

/// `exp`'s `x * log2 e`, made fp16 under its kernel ([`vs_kernel16`]).
fn exp_product(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    let claimed = q.medium && q.at.a == AluOp::Fmul && vs_exp_product(q.vs, q.m, q.w, q.at.id, &q.at.s, q.at.width);
    Ok(claimed.then_some(Form::ExpProduct))
}

/// The mediump sum an `int()` alone reads, of a mediump attribute's lane
/// and a constant ([`vs_f2i_sum16`]).
fn f2i_sum(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    if !q.medium || q.at.a != AluOp::Fadd || q.at.width != 1 {
        return Ok(None);
    }
    Ok(vs_f2i_sum16(q.vs, q.m, q.w, q.at.id, &q.at.s)?.map(|(n, c, k)| Form::F2iSum(n, c, k)))
}

/// A scalar mediump product or sum of a shader that halves a mediump local
/// again and again: its constant chains folded ([`vs_chain16`]).
fn chain(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    let claimed = q.medium
        && q.vs.chain16
        && product_or_sum(q.at.a)
        && q.at.width == 1
        && vs_chain16_operands(q.vs, q.m, q.w, &q.at.s)?;
    Ok(claimed.then_some(Form::Chain))
}

/// The operation is a mediump vector's of a shader that halves a mediump
/// vector local's swizzled lanes again and again, outside a kept loop.
fn in_vec_chain(q: &Ask<'_, '_, '_, '_>) -> bool {
    q.medium && q.vs.chain16v && !q.at.kept && q.at.width >= 2
}

/// Such a shader's product or sum: fp16 on the narrowed pairs the chain
/// started from, its constants folded ([`vs_vchain16`]).
fn vec_chain(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    let claimed =
        product_or_sum(q.at.a) && in_vec_chain(q) && vs_vchain16_operands(q.vs, q.m, q.w, &q.at.s, q.at.width)?;
    Ok(claimed.then_some(Form::VecChain))
}

/// Such a shader's vector insert at a constant index (`tmp[i] = coords.x`
/// of an unrolled loop): a mixed pair is a 16-bit select under the constant
/// mask ([`vs_vchain16_select`]).
fn vec_chain_select(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    let claimed =
        q.at.a == AluOp::Bcsel && in_vec_chain(q) && vs_vchain16_select_ok(q.vs, q.m, q.w, &q.at.s, q.at.width)?;
    Ok(claimed.then_some(Form::VecChainSelect))
}

/// Such a shader's read of an array of mediump vectors at a run-time index:
/// the index bisected, each pair selected at 16 bits ([`vs_vchain16_index`]).
fn vec_chain_index(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    if q.at.a != AluOp::Bcsel || !in_vec_chain(q) {
        return Ok(None);
    }
    Ok(vs_vchain16_index_ok(q.vs, q.m, q.w, &q.at.s, q.at.width)?.map(|(ent, n)| Form::VecChainIndex(ent, n)))
}

/// A product or sum the front end classed mediump over a mediump local's
/// narrowed lanes and constants, in lane pairs ([`vs_alu16`]).
fn pairs(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    let claimed = q.medium && product_or_sum(q.at.a) && vs_pairs16(q.vs, q.m, q.w, &q.at.s, q.at.width)?;
    Ok(claimed.then_some(Form::Pairs))
}

/// A kept loop's head test of its fp16 counter ([`vs_kept_cmp16`]).
fn kept_compare(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    if !q.medium || q.at.a != AluOp::Flt || !q.at.kept || q.at.width != 1 {
        return Ok(None);
    }
    Ok(vs_kept_cmp16(q.vs, q.w, &q.at.s).map(Form::KeptCompare))
}

/// The operation `a` of a mediump local's lanes, mediump attributes'
/// ([`vs_abs16`]).
fn of_local(q: &Ask<'_, '_, '_, '_>, a: &[AluOp], form: Form) -> Result<Option<Form>, MaliError> {
    let claimed = q.medium && a.contains(&q.at.a) && vs_abs16(q.vs, q.m, q.w, &q.at.s, q.at.width)?;
    Ok(claimed.then_some(form))
}

/// One lane at a time ([`vs_fabs16`]).
fn abs(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    of_local(q, &[AluOp::Fabs], Form::Abs)
}

/// [`vs_ffract16`].
fn fract(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    of_local(q, &[AluOp::Ffract], Form::Fract)
}

/// [`vs_ceilsign16`], which leaves the lanes with no reference to the walk.
fn ceil_sign(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    of_local(q, &[AluOp::Fceil, AluOp::Fsign], Form::CeilSign)
}

/// A mediump product of a mediump local's lanes, one attribute's, and one
/// constant, on the load's narrowed pairs ([`vs_fmul16_input`]).
fn input_product(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    if !q.medium || q.at.a != AluOp::Fmul {
        return Ok(None);
    }
    Ok(vs_fmul16_input_ok(q.vs, q.m, q.w, &q.at.s, q.at.width, q.at.id)?.map(Form::InputProduct))
}

/// An operation over fp16 uniforms and mediump attributes, the uniform's
/// words read whole ([`vs_alu16u`]).
fn uniform(q: &Ask<'_, '_, '_, '_>) -> Result<Option<Form>, MaliError> {
    let claimed = q.medium
        && matches!(q.at.a, AluOp::Fmul | AluOp::Fadd | AluOp::Ffma | AluOp::Fneg)
        && vs_uniform16(q.vs, q.m, q.w, q.at.a, &q.at.s, q.at.width)?;
    Ok(claimed.then_some(Form::Uniform))
}
