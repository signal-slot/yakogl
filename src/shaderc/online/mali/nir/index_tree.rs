// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The element masks of a 32-bit store at a run-time index into a
//! four-element array ([`vs_index_tree`]).

use super::*;

/// The elements of one write at a run-time index (lower.rs `store_among` /
/// `chain_write_at`: per element `bcsel(ieq(i, k), v, load(element))`, the
/// compare one bool of a splat constant).
struct Write {
    /// the element of the select being walked
    k: usize,
    /// how many elements
    n: usize,
    /// per element, the old value's load (its local and lane swizzle)
    old: [Option<(usize, [u8; 4])>; 4],
}

/// The [`Write`] of the select of operands `s`, from the write's other
/// selects (the same index and value, every element once). The module's
/// origin table is not kept on this path, so the shape alone says it.
fn write(m: &Module<'_>, s: &[ir::Src; 3]) -> Option<Write> {
    let load = |old: ir::Src| match m.def(old.val) {
        Some(&IrOp::LoadLocal { local, index: None, .. }) => Some((local.0 as usize, old.swizzle)),
        _ => None,
    };
    /* the old value a load of the element's own local (a lane read's
     * chain, lower.rs `select_among`, selects among elements instead) */
    load(s[2])?;
    let key = |c: ir::Src| match m.def(c.val) {
        Some(&IrOp::Alu(AluOp::Ieq, [i, kc, _])) if c.swizzle == [c.swizzle[0]; 4] => match m.def(kc.val) {
            Some(&IrOp::ConstI32(kv)) if kv == [kv[0]; 4] => Some((i.val, i.swizzle[0], kv[0])),
            _ => None,
        },
        _ => None,
    };
    let (iv, isw, k) = key(s[0])?;
    let mut w = Write { k: usize::try_from(k).ok()?, n: 0, old: [None; 4] };
    let mut seen = 0u32;
    for op in m.instrs.iter() {
        let IrOp::Alu(AluOp::Bcsel, [c, v, old]) = *op else { continue };
        if v != s[1] {
            continue;
        }
        let Some(o) = load(old) else { continue };
        match key(c) {
            Some((jv, jsw, kj)) if jv == iv && jsw == isw => {
                if !(0..4).contains(&kj) || seen & (1 << kj) != 0 {
                    return None;
                }
                seen |= 1 << kj;
                w.old[kj as usize] = Some(o);
            }
            _ => {}
        }
    }
    w.n = seen.count_ones() as usize;
    (seen == (1u32 << w.n) - 1 && w.k < w.n).then_some(w)
}

/// A store at a run-time index into an array of four 32-bit elements (a
/// varying array, deqp_posvaryres_var_float_static: `var[ui_one] = x`), as
/// Mesa builds it: `nir_lower_indirect_derefs_to_if_else_trees`
/// (pan_shader.c) bisects the index with `ilt` (`i < 2`, then `i < 1` or
/// `i < 3`), `nir_opt_peephole_select` flattens the tree and
/// nir_opt_algebraic.py joins the nested selects' conditions, in this order:
///
/// * element 3: `bcsel(ior(lt2, lt3), old, v)`;
/// * element 2: `bcsel(iand(lt3, inot(lt2)), v, old)`;
/// * element 1: `bcsel(iand(lt2, inot(lt1)), v, old)`;
/// * element 0: `bcsel(iand(lt2, lt1), v, old)`;
///
/// each `CSEL.u32.eq` on its mask, the `inot` a `LSHIFT_OR.i32 r, 0x0,
/// 0x0.b00, lt.not` of its own (Mesa's NIR and words of
/// deqp_posvaryres_var_float_static), an element's lanes together
/// (`var_vec2_static`: both lanes' `CSEL` after the element's mask). The
/// front end's selects come element 0 first, lane by lane, so the first one
/// walked builds every element's every lane in Mesa's order, on the
/// elements' values in the walk's locals (no element's store comes
/// between), and the later ones are those nodes again (CSE'd). `lt3` is
/// made before `lt2`: the tree is made at CSO creation (pan_shader.c:568),
/// before the postprocess `nir_opt_move` run ([`vs_move_postprocess`]),
/// and after that run and [`move_all`] the back end's schedule puts
/// `lt3`'s `ICMP_OR` first, as Mesa's. `c` is the select's compare of lane `l`
/// (the front end's `ieq(i, k)`), `t` and `e` its value and old value per
/// lane as the walk has them, `lanes` its width. None for any other select
/// (a vector's lane, an array of another length, a 16-bit arm), which keeps
/// its form.
#[allow(clippy::too_many_arguments)]
pub(super) fn vs_index_tree(
    vs: &mut Nir<'_>,
    m: &Module<'_>,
    w: &Walk<'_>,
    s: &[ir::Src; 3],
    lanes: usize,
    l: usize,
    c: Val,
    t: &[Val; 4],
    e: &[Val; 4],
) -> Result<Option<Val>, MaliError> {
    let Some(wr) = write(m, s).filter(|wr| wr.n == 4) else { return Ok(None) };
    let k = wr.k;
    let i = match c {
        Val::Lane(n, 0) => match vs.nodes[n as usize] {
            NirNode {
                kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)),
                src: [i @ Val::Lane(..), Val::Const(kc), Val::Undef],
                bits: 32,
                width: 1,
            } if kc as usize == k => i,
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    /* every element's old value per lane, this one's as the walk has it */
    let lanes = lanes.clamp(1, 4);
    let mut olds = [[Val::Undef; 4]; 4];
    for (j, o) in olds.iter_mut().enumerate() {
        for (q, oq) in o.iter_mut().enumerate().take(lanes) {
            *oq = match wr.old[j] {
                _ if j == k => e[q],
                Some((local, sw)) => w.locals.get(local).map_or(Val::Undef, |x| x[sw[q] as usize & 3]),
                None => Val::Undef,
            };
        }
    }
    let wide = |v: Val| match v {
        Val::Lane(n, _) => vs.nodes[n as usize].bits == 32 && !vs_is_f16(vs, v),
        Val::Const(_) => true,
        _ => false,
    };
    if l >= lanes || !t[..lanes].iter().all(|&x| wide(x)) || !olds.iter().all(|o| o[..lanes].iter().all(|&x| wide(x))) {
        return Ok(None);
    }
    let u = Val::Undef;
    let lt = |vs: &mut Nir<'_>, b: u32| vs.alu(Alu::Icmp(Cmpf::Lt), i, Val::Const(b), u);
    let mut sel = [Val::Undef; 4];
    let mut each = |vs: &mut Nir<'_>, j: usize, c: Val, old_first: bool| -> Result<(), MaliError> {
        for q in 0..lanes {
            let (a, b) = if old_first { (olds[j][q], t[q]) } else { (t[q], olds[j][q]) };
            let v = vs.alu(Alu::Bcsel, c, a, b)?;
            if q == l {
                sel[j] = v;
            }
        }
        Ok(())
    };
    let lt3 = lt(vs, 3)?;
    let lt2 = lt(vs, 2)?;
    let c3 = vs.alu(Alu::Ior, lt2, lt3, u)?;
    each(vs, 3, c3, true)?;
    let n2 = vs.alu(Alu::Inot, lt2, u, u)?;
    let c2 = vs.alu(Alu::Iand, lt3, n2, u)?;
    each(vs, 2, c2, false)?;
    let lt1 = lt(vs, 1)?;
    let n1 = vs.alu(Alu::Inot, lt1, u, u)?;
    let c1 = vs.alu(Alu::Iand, lt2, n1, u)?;
    each(vs, 1, c1, false)?;
    let c0 = vs.alu(Alu::Iand, lt2, lt1, u)?;
    each(vs, 0, c0, false)?;
    Ok(Some(sel[k]))
}
