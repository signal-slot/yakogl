// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! TEX_MULTI's colour beside terrain's look-ups (glmark2 terrain fs c549
//! and 4d26; docs/notes/mali-tilt-shift.md section 4).

use super::*;

/// The nodes of `f` a look-up's coordinate reads, through any operation.
pub(super) fn under_coords(f: &Fs<'_>) -> [bool; MAX_NODES] {
    let mut under = [false; MAX_NODES];
    for k in (0..f.nir.len).rev() {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        let arity = match nd.kind {
            Kind::Tex => 2,
            Kind::Alu(op) if under[id as usize] => op.arity(),
            _ => 0,
        };
        for v in &nd.src[..arity] {
            if let Val::Lane(n, _) | Val::Pair(n, _) = *v {
                under[n as usize] = true;
            }
        }
    }
    under
}

/// "Propagate constants up multiplication chains"
/// (nir_opt_algebraic.py:2394) on the colour of a TEX_MULTI shader
/// ([`multi16`]): `fmul(fmul(a, b), #c)`, the inner product read once and
/// neither of its operands a constant, is `fmul(fmul(a, c), b)`. Terrain fs
/// c549's `0.5 * normalize(n) + 0.5` reaches NIR as `fmul(fmul(n, rsq),
/// 0.5)` and leaves the rule as `fmul(fmul(n, 0.5), rsq)`, which the late
/// fusion makes `ffma(n * 0.5, rsq, 0.5)` (gm2_terrtex_2: `FMA.v2f16 r0,
/// r0^, 0x38000000.h11, 0x0.neg`, then `FMA.v2f16 r0, r0^, r2.h00,
/// 0x38000000.h11`). Only the one-lane fp16 products no coordinate reads:
/// the coordinates' are [`tilt_steps`]'s.
pub(super) fn colour_products(f: &mut Fs<'_>) {
    let under = under_coords(f);
    for k in 0..f.nir.len {
        let id = f.nir.order[k];
        let nd = f.nir.nodes[id as usize];
        if nd.kind != Kind::Alu(Alu::Fmul) || nd.bits != 16 || nd.width != 1 || under[id as usize] {
            continue;
        }
        let (c, inner) = match (nd.src[0], nd.src[1]) {
            (c @ Val::Const(_), Val::Lane(m, 0)) | (Val::Lane(m, 0), c @ Val::Const(_)) => (c, m),
            _ => continue,
        };
        let p = f.nir.nodes[inner as usize];
        let product = p.kind == Kind::Alu(Alu::Fmul) && p.bits == 16 && p.width == 1;
        let constant = p.src[..2].iter().any(|v| matches!(v, Val::Const(_)));
        if !product || constant || f.nir.uses(inner).count() != 1 {
            continue;
        }
        /* the inner product keeps its place and becomes `a * c` */
        f.nir.nodes[inner as usize].src = [p.src[0], c, Val::Undef];
        f.nir.nodes[id as usize].src = [Val::Lane(inner, 0), p.src[1], Val::Undef];
    }
}

/// The x and y lanes of a colour's vector product by a constant whose
/// operands are two scalars a constructor put side by side (terrain fs
/// c549's `vec3(dx, dy, height)` under `normalize` and `0.5 *`): NIR keeps
/// a 16-bit operation's first two lanes one operation
/// (`nir_lower_alu_width` with `bi_vectorize_filter`), reading the `vec2`
/// of the two scalars, and the third lane its own (gm2_terrtex_2:
/// `MKVEC.v2i16 r0, r1^.h0, r0^.h0`, `FMA.v2f16 r0, r0^, 0x38000000.h11,
/// 0x0.neg`, then the uniform lane's `FMA.v2f16 r1, u2.w0.h00, ..`). The
/// two products of one IR operation that stand side by side become one of
/// two lanes where the first stood, the `vec2` right before it; their
/// readers pair after them ([`vectorize16`]).
pub(super) fn pair_built(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let under = under_coords(f);
    let half = |v: u32| f16_rtne(v).map(u32::from).ok_or(MaliError::Fp16Inexact);
    let mut k = 0;
    while k + 1 < f.nir.len {
        let (a, b) = (f.nir.order[k], f.nir.order[k + 1]);
        k += 1;
        let (x, y) = (f.nir.nodes[a as usize], f.nir.nodes[b as usize]);
        let product = |n: NirNode| n.kind == Kind::Alu(Alu::Fmul) && n.bits == 16 && n.width == 1;
        let one_op = f.origin[a as usize] == f.origin[b as usize] && f.pass[a as usize] == f.pass[b as usize];
        if !product(x) || !product(y) || !one_op || under[a as usize] || under[b as usize] {
            continue;
        }
        let ([p, Val::Const(c), _], [q, Val::Const(d), _]) = (x.src, y.src) else { continue };
        let (Some((n, _)), Some((m, _))) = (alu16(f, p), alu16(f, q)) else { continue };
        /* two scalars of two statements: the lanes of one vector
         * operation pair by themselves ([`vectorize16`]) */
        if c != d || n == m || f.origin[n as usize] == f.origin[m as usize] {
            continue;
        }
        let vec = NirNode { kind: Kind::Alu(Alu::Vec2), src: [p, q, Val::Undef], bits: 16, width: 2 };
        let vid = f.nir.insert_before(k - 1, vec)?;
        f.origin[vid as usize] = f.origin[a as usize];
        f.pass[vid as usize] = f.pass[a as usize];
        let h = half(c)?;
        f.nir.nodes[a as usize] = NirNode {
            kind: x.kind,
            src: [Val::Pair(vid, Swz::H01), Val::Const(h | h << 16), Val::Undef],
            bits: 16,
            width: 2,
        };
        redirect(f, b, Val::Lane(a, 1));
        /* past the `vec2`'s shift and the second lane */
        k += 2;
    }
    nir::dce(&mut f.nir, None);
    Ok(())
}

/// The two lanes of a colour's vector product whose first operands are a
/// constant and a uniform's lane, a constructor's (terrain fs 4d26's
/// `vec4(vec3(1.0), uOpacity) * mix(..)`: the z and w lanes; x and y, by
/// 1.0 twice, fold): NIR's operation of two lanes reads the `vec2` of the
/// two (gm2_terrtex_3: `MOV.i32 r2, u3.w0`, `MKVEC.v2i16 r2, u5.w0.h0,
/// r2^.h0`, `FMA.v2f16 r1, r2^, r1^, 0x0.neg`). Made once [`vectorize16`]
/// paired the other operand's lanes: the two products of one IR operation,
/// side by side, over the two lanes of one value.
pub(super) fn pair_scaled(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let uniform = |f: &Fs<'_>, v: Val| matches!(v, Val::Lane(n, 0) if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 16, .. }));
    let mut k = 0;
    while k + 1 < f.nir.len {
        let (a, b) = (f.nir.order[k], f.nir.order[k + 1]);
        k += 1;
        let (x, y) = (f.nir.nodes[a as usize], f.nir.nodes[b as usize]);
        let product = |n: NirNode| n.kind == Kind::Alu(Alu::Fmul) && n.bits == 16 && n.width == 1;
        let one_op = f.origin[a as usize] == f.origin[b as usize] && f.pass[a as usize] == f.pass[b as usize];
        if !product(x) || !product(y) || !one_op {
            continue;
        }
        let ([p, Val::Lane(n, 0), _], [q, Val::Lane(m, 1), _]) = (x.src, y.src) else { continue };
        let mixed = (matches!(p, Val::Const(_)) && uniform(f, q)) || (uniform(f, p) && matches!(q, Val::Const(_)));
        let value = f.nir.nodes[n as usize];
        if n != m || !mixed || !matches!(value.kind, Kind::Alu(_)) || value.bits != 16 || value.width != 2 {
            continue;
        }
        let vec = NirNode { kind: Kind::Alu(Alu::Vec2), src: [p, q, Val::Undef], bits: 16, width: 2 };
        let vid = f.nir.insert_before(k - 1, vec)?;
        f.origin[vid as usize] = f.origin[a as usize];
        f.pass[vid as usize] = f.pass[a as usize];
        f.nir.nodes[a as usize] = NirNode {
            kind: x.kind,
            src: [Val::Pair(vid, Swz::H01), Val::Pair(n, Swz::H01), Val::Undef],
            bits: 16,
            width: 2,
        };
        redirect(f, b, Val::Lane(a, 1));
        /* past the `vec2`'s shift and the second lane */
        k += 2;
    }
    nir::dce(&mut f.nir, None);
    Ok(())
}

/// The varying lane a conversion's lane `v` converts ([`convert_inputs16`]):
/// its location and component.
fn converted_lane(f: &Fs<'_>, v: Val) -> Option<(u8, u8)> {
    let Val::Lane(n, c) = v else { return None };
    match f.nir.nodes[n as usize] {
        NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width, src } => {
            f.input_lane(if width == 2 { src[c as usize & 1] } else { src[0] })
        }
        _ => None,
    }
}

/// `p` and `q` are a varying's x and y, lanes of two different conversions,
/// on the TEX_MULTI route ([`multi16`]): the link packed the `vec3` varying
/// across two slots' pairs, and Mesa converts the loaded vectors' aligned
/// pairs. `nir_lower_alu_width` keeps the first two lanes of an operation
/// on the varying one operation of two lanes, and the varying's `.xy`
/// there is the `vec2` of the two conversions' lanes, one value for every
/// operation that reads it (terrain fs 4d26's tangent frame, `mat3(
/// vTangent, vBinormal, vNormal) * n`, gm2_terrtex_4: `MKVEC.v2i16 r9,
/// r3.h1, r4.h0`, `FMA.v2f16 r9, r9^, r6.h11, 0x0.neg`, then z's
/// `FMA.v2f16 r4, r4^.h11, r6.h11, 0x0.neg`; gm2_terrtex_5's `v_eye`:
/// `MKVEC.v2i16 r8, r8^.h1, r2.h0` for the sum and the product). The pair
/// [`vectorize16`] makes reads that `vec2`.
pub(super) fn frame16(f: &Fs<'_>, p: Val, q: Val) -> bool {
    let (Val::Lane(n, _), Val::Lane(m, _)) = (p, q) else { return false };
    n != m
        && multi16(f)
        && matches!((converted_lane(f, p), converted_lane(f, q)),
            (Some((l, c)), Some((k, d))) if l == k && c % 2 == 0 && d == c + 1)
}

/// `pow(a, b)` of two fp16 lanes on the TEX_MULTI route ([`multi16`]): the
/// front end's `exp2(b * log2(a))` is NIR's `fpow` (nir_opt_algebraic.py:
/// 1872), which `bi_lower_bit_size` evaluates at fp32: both operands
/// widened, `bi_fpow_32`, the result narrowed (terrain fs 4d26's `pow(
/// pointDotNormalHalf, uShininess)`, gm2_terrtex_5: `F16_TO_F32 r0,
/// r0^.h0`, `FREXPE.f32.log` .. `F16_TO_F32 r5, u11.w0.h0`, `FMA_RSCALE.f32
/// r0, r5^, r0^, 0x0.neg, u18.w0` .. `FADD.f32 r0.h0, r0^, 0x0.neg`). The
/// base's widening stands where the `log2` did, the exponent's, the `fpow`
/// and the narrowing where the `exp2` did.
pub(super) fn pow16(f: &mut Fs<'_>) -> Result<(), MaliError> {
    let u = Val::Undef;
    let lone = |f: &Fs<'_>, v: Val, op: Alu| match v {
        Val::Lane(n, 0) => {
            let nd = f.nir.nodes[n as usize];
            (nd.kind == Kind::Alu(op) && nd.bits == 16 && nd.width == 1 && f.nir.uses(n).count() == 1).then_some(n)
        }
        _ => None,
    };
    let mut k = 0;
    while k < f.nir.len {
        let e = f.nir.order[k];
        k += 1;
        let nd = f.nir.nodes[e as usize];
        if nd.kind != Kind::Alu(Alu::Fexp2) || nd.bits != 16 || nd.width != 1 {
            continue;
        }
        let Some(p) = lone(f, nd.src[0], Alu::Fmul) else { continue };
        let [x, y, _] = f.nir.nodes[p as usize].src;
        let (l, b) = match (lone(f, x, Alu::Flog2), lone(f, y, Alu::Flog2)) {
            (Some(l), None) => (l, y),
            (None, Some(l)) => (l, x),
            _ => continue,
        };
        if !matches!(b, Val::Lane(..)) {
            continue;
        }
        let a = f.nir.nodes[l as usize].src[0];
        /* in place: the `log2` is the base's widening, the product the
         * exponent's (moved to where the `exp2` stands), the `exp2` the
         * `fpow`; the narrowing a new node after it */
        f.nir.nodes[l as usize] = NirNode { kind: Kind::Alu(Alu::F2f32), src: [a, u, u], bits: 32, width: 1 };
        f.nir.nodes[p as usize] = NirNode { kind: Kind::Alu(Alu::F2f32), src: [b, u, u], bits: 32, width: 1 };
        let at = f.nir.order[..f.nir.len].iter().position(|&o| o == p).ok_or(MaliError::Defect(Defect::IrIndex))?;
        if at + 1 < k - 1 {
            f.nir.order.copy_within(at + 1..k - 1, at);
            f.nir.order[k - 2] = p;
        }
        let narrow = NirNode { kind: Kind::Alu(Alu::F2f16), src: [Val::Lane(e, 0), u, u], bits: 16, width: 1 };
        let id = f.nir.insert_before(k, narrow)?;
        f.nir.block[id as usize] = f.nir.block[e as usize];
        f.origin[id as usize] = f.origin[e as usize];
        f.pass[id as usize] = f.pass[e as usize];
        redirect(f, e, Val::Lane(id, 0));
        f.nir.nodes[id as usize].src[0] = Val::Lane(e, 0);
        f.nir.nodes[e as usize] =
            NirNode { kind: Kind::Alu(Alu::Fpow), src: [Val::Lane(l, 0), Val::Lane(p, 0), u], bits: 32, width: 1 };
        k += 1;
    }
    Ok(())
}
