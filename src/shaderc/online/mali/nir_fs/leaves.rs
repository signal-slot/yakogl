// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The selection's leaves: texture descriptors, uniform-block loads,
//! conversions and look-ups.

use super::*;

/// Look-up `j` of a highp shader ([`tex`]): a computed coordinate's two
/// values, or a cube's S, T and explicit level's word, selected before it.
/// A mediump shader's computed coordinate ([`kept16`]) is fp16 lanes,
/// which the look-up reads converted (`F16_TO_F32` of each, lower_precision's
/// `f162f` at the edge of the lowered tree; cflow_148_texbranch's
/// `F16_TO_F32 r4, r3.h1` and `F16_TO_F32 r3, r3^.h0` before each pass's
/// `TEX_SINGLE`).
pub(super) fn tex_highp(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    j: usize,
    lv: &mut Leaves,
    val: &[Option<Src>],
    rows: &mut u128,
) -> Result<(), MaliError> {
    let t = f.look_ups().get(j).copied().ok_or(MaliError::Defect(Defect::IrIndex))?;
    let nd = f.nir.nodes[t.node as usize];
    let mut staging = [Src::NULL; 3];
    let n = match t {
        TexLookup { cube: Some(Cube { lod: CubeLod::Explicit }), .. }
        | TexLookup { array: true, .. }
        | TexLookup { d3: true, .. }
        | TexLookup { shadow: true, .. } => 3,
        TexLookup { cube: Some(_), bias, .. } if bias != Val::Undef => 3,
        TexLookup { coord: TexCoord::Computed, .. } => 2,
        _ => 0,
    };
    for (k, x) in staging.iter_mut().enumerate().take(n) {
        let v = nd.src[k];
        *x = src32(f, lv, val, v)?;
        let f16 = matches!(v, Val::Lane(m, _) if f.nir.nodes[m as usize].bits == 16);
        if f16 {
            *x = Src::ssa(row(p, rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &[*x])?);
        }
    }
    tex(p, f, j, lv, (n > 0).then_some(&staging[..n]))
}

/// The table handle `pan_nir_load_va_desc` loads a texture descriptor
/// through: the texture table (`PAN_TABLE_TEXTURE`, 4) in the low byte of
/// `pan_res_handle(62, 0)` (pan_nir.h:67-71; intbig_case42.expect.json's
/// FAU word `3e000004`).
pub(super) const TEX_TABLE_HANDLE: u32 = (62 << 24) | 4;

/// A read of a texture descriptor for `textureSize` ([`Kind::TexDesc`],
/// node `id`): `LD_PKA` of the table handle at the descriptor's offset (32
/// bytes each, [`layout`] numbers them) plus the field's byte. The first
/// eight bytes are `LD_PKA.i64`, split into two words
/// (intbig_case42.expect.json: `LD_PKA.i64.unsigned.slot1 @r2:r3, 0x0,
/// u2.w1`; texmore_46's second descriptor `IADD_IMM.i32 r1, 0x0, #0x20`
/// then `LD_PKA.i64 ... r1^, u2.w0`), or, when nothing reads the second
/// word (a 3D texture's size read at its depth alone, texmore_48),
/// `nir_opt_shrink_vectors` keeps the first half only: `LD_PKA.i16` of one
/// register (`LD_PKA.i16.unsigned.slot0 @r0, 0x0, u2.w1`). A second word
/// read at its low half alone would be three halves (`LD_PKA.i48`), which
/// no reference draws. A 16-bit field (the depth, the layer count) is
/// `LD_PKA.i16` at its byte (texmore_46's `IADD_IMM.i32 r3, 0x0, #0x38`
/// then `LD_PKA.i16.unsigned.slot2 @r3, r3^, u2.w0`).
pub(super) fn tex_desc(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    lv: &mut Leaves,
    val: &mut [Option<Src>],
    id: u16,
) -> Result<(), MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    let Kind::TexDesc { sampler, byte } = f.nir.nodes[id as usize].kind else { return Err(defect) };
    let index = f.sampler_index(sampler)?;
    let off = Src::of(Idx::Const(32 * u32::from(index) + u32::from(byte)));
    let handle = Src::of(Idx::Const(TEX_TABLE_HANDLE));
    if byte != 0 {
        let r = alu(p, Op::LdPka { words: 1, half: true }, &[off, handle])?;
        *val.get_mut(id as usize).ok_or(defect)? = Some(Src::ssa(r));
        return Ok(());
    }
    let k = f.size_of(id).ok_or(defect)?;
    let halves =
        f.nir.uses(id).fold(0u8, |m, (u, s)| match (f.nir.nodes[u as usize].src[s], f.nir.nodes[u as usize].kind) {
            (Val::Lane(_, 1), Kind::Alu(Alu::Extract16(h))) => m | 1 << (2 + h),
            (Val::Lane(_, 1), _) => m | 0b1100,
            _ => m | 1,
        });
    let words = match halves {
        0b0001 => 1,
        h if h & 0b1000 != 0 => 2,
        _ => return Err({ std::eprintln!("CFTRACE TexKind {}:{}", file!(), line!()); MaliError::TexKind }),
    };
    let r = alu(p, Op::LdPka { words, half: words == 1 }, &[off, handle])?;
    let d = lv.desc.get_mut(k).ok_or(defect)?;
    *d = if words == 2 {
        let w = split(p, r, 2)?;
        [Some(w[0]), Some(w[1])]
    } else {
        [Some(r), Some(r)]
    };
    Ok(())
}

/// `lanes` (a look-up's texels read) is whole aligned pairs: `.rg`, `.ba`
/// or all four.
pub(super) fn aligned_pairs(lanes: u8) -> bool {
    lanes != 0 && lanes & !0xf == 0 && (0..2).all(|h| matches!(lanes >> (2 * h) & 3, 0 | 3))
}

/// The texels look-up `t` writes: those the colour reads
/// (`nir_def_components_read`, bifrost_compile.c:3522; case 42's `.a` of
/// the fetch, texmore_2's `.rgb`, cflow_148_texbranch's `.r`, `.g` and `.b`
/// alone), an fp32 look-up's from the lowest one read (unitype_100.expect
/// .json's `.ba`). The pair path packs the texels as a prefix
/// ([`Leaf::TexLane`]): a mediump look-up read at lanes with a gap is
/// refused there ([`select`]).
pub(super) fn tex_mask(t: &TexLookup, f16: bool) -> u8 {
    let tail = (1u8 << (8 - t.lanes.leading_zeros())) - 1;
    if t.array || f16 || t.lanes == 0 {
        t.lanes
    } else {
        tail & !((1u8 << t.lanes.trailing_zeros()) - 1)
    }
}

/// What ends block `b` of a highp shader (`emit_if`, bifrost_compile.c:
/// 3697-3735): before an `if`, `BRANCHZ.i16.eq cond.h0` to the else side's
/// first block (taken when the mask's low half is zero); at the end of a
/// then side, the jump to the join (`bi_jump`, a `BRANCHZ.i16.eq` on the
/// zero constant after `va_lower_isel`), or to its loop's exit for a then
/// side that ends in a `break` (`bi_emit_jump`). The else side falls
/// through. A kept loop's latch jumps back to its header (`emit_loop`).
pub(super) fn end_block(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    lv: &Leaves,
    val: &[Option<Src>],
    b: u8,
) -> Result<(), MaliError> {
    let jump = |p: &mut Prog<'_>, target: u8| -> Result<(), MaliError> {
        p.push(Ins::new(Op::Branchz { target, eq: true }, &[], &[Src::of(Idx::Const(0))]))?;
        Ok(())
    };
    for r in f.nir.live_ifs() {
        if r.before == b {
            /* the mask's low half; the high one of a 16-bit compare of two
             * lanes whose second this `if` tests (`nir_opt_vectorize` pairs
             * the guards' compares two by two, cflow_148_texbranch's
             * `BRANCHZ.eq.reconverge r2^.h1, offset:482`) */
            let c = src32(f, lv, val, r.cond)?;
            let cond = if c.swz == Swz::H11 { c } else { c.swz(Swz::H00) };
            p.push(Ins::new(Op::Branchz { target: r.else_first, eq: true }, &[], &[cond]))?;
        } else if r.then_last == b {
            match r.brk {
                Some(lp) => jump(p, f.nir.loops[lp as usize].exit)?,
                None => jump(p, r.after)?,
            }
        }
    }
    for r in f.nir.loops[..f.nir.nloops].iter().filter(|r| r.latch == b) {
        jump(p, r.header)?;
    }
    Ok(())
}

/// A front-end operation on integers or booleans, or a conversion between
/// them and floats: a mediump shader's [`Fs::int_lane`].
pub(super) fn int_op(a: AluOp) -> bool {
    use AluOp::*;
    matches!(
        a,
        Iadd | Imul
            | Idiv
            | Ineg
            | Ishl
            | Ishr
            | Ushr
            | Iand
            | Ior
            | Ixor
            | Ilt
            | Ile
            | Ult
            | Ule
            | Ieq
            | Ine
            | B2i
            | B2f
            | I2b
            | F2b
            | Bnot
            | Inot
            | F2i
            | I2f
            | U2f
    )
}

/// The sources a front-end operation reads: the front end's own
/// [`AluOp::arity`] (`iand`, `ior` and the other two-source integer ops
/// read two; docs/notes/mali-indexed-locals.md 7.2).
pub(in super::super) fn ir_arity(a: AluOp) -> usize {
    a.arity()
}

/// [`emit::emit`], noting the row in `rows`.
pub(in super::super) fn row(p: &mut Prog<'_>, rows: &mut u128, r: Row, s: &[Src]) -> Result<u16, MaliError> {
    *rows |= emit::bit(r);
    emit::emit(p, r, s)
}

/// `fmul(b2f(c), b)` is `bcsel(c, b, 0.0)` (nir_opt_algebraic.py:1695)
/// unless the product is only used by an fadd (which fuses it), measured
/// on s4_b2f: `float(v.x > 0.5) * v.y` is one `CSEL`. The product's node
/// becomes the select, where it stands.
pub(super) fn b2f_products(nir: &mut Nir<'_>) {
    for k in 0..nir.len {
        let x = nir.order[k];
        let nd = nir.nodes[x as usize];
        if nd.kind != Kind::Alu(Alu::Fmul) || nir.only_used_by_fadd(x) {
            continue;
        }
        let b2f = |v: Val| match v {
            Val::Lane(n, 0) if nir.nodes[n as usize].kind == Kind::Alu(Alu::B2f) => Some(nir.nodes[n as usize].src[0]),
            _ => None,
        };
        let (cond, other) = match (b2f(nd.src[0]), b2f(nd.src[1])) {
            (Some(c), None) => (c, nd.src[1]),
            (None, Some(c)) => (c, nd.src[0]),
            _ => continue,
        };
        nir.nodes[x as usize] = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [cond, other, Val::Const(0)], ..nd };
    }
}

/// The clamp forms Mesa's late rules make of a `fmax`/`fmin` with a
/// constant (bifrost_nir_algebraic.py:35-36: `fmin(fmax(a, -1.0), 1.0)` and
/// `fmax(fmin(a, 1.0), -1.0)` are `fsat_signed`; `fmax(a, 0.0)` is
/// `fclamp_pos`, which [`Fs::lane32`] makes), and a negated `b2f` in a
/// product (nir_opt_algebraic.py:1696): each a `FCLAMP`/`bcsel` no
/// reference draws yet, refused.
pub(super) fn clamp_forms(nir: &Nir<'_>) -> Result<(), MaliError> {
    const F32_ONE: u32 = 0x3f80_0000;
    const F32_MINUS_ONE: u32 = 0xbf80_0000;
    let is_alu = |v: Val, op: Alu| matches!(v, Val::Lane(n, 0) if nir.nodes[n as usize].kind == Kind::Alu(op));
    let has = |nd: &NirNode, c: u32| nd.src[..2].contains(&Val::Const(c));
    /* `v` is `op` with the constant `c` as a source */
    let is_with = |v: Val, op: Alu, c: u32| match v {
        Val::Lane(n, 0) => nir.nodes[n as usize].kind == Kind::Alu(op) && has(&nir.nodes[n as usize], c),
        _ => false,
    };
    for &x in &nir.order[..nir.len] {
        let nd = nir.nodes[x as usize];
        let bad = match nd.kind {
            Kind::Alu(Alu::Fmax) => {
                has(&nd, F32_MINUS_ONE) && nd.src[..2].iter().any(|v| is_with(*v, Alu::Fmin, F32_ONE))
            }
            Kind::Alu(Alu::Fmin) => {
                has(&nd, F32_ONE) && nd.src[..2].iter().any(|v| is_with(*v, Alu::Fmax, F32_MINUS_ONE))
            }
            Kind::Alu(Alu::Fmul) => nd.src[..2].iter().any(|v| match *v {
                Val::Lane(n, 0) => {
                    let m = nir.nodes[n as usize];
                    m.kind == Kind::Alu(Alu::Fneg) && is_alu(m.src[0], Alu::B2f)
                }
                _ => false,
            }),
            _ => false,
        };
        if bad {
            return Err({ std::eprintln!("CFTRACE AlgebraicForm {}:{}", file!(), line!()); MaliError::AlgebraicForm });
        }
    }
    Ok(())
}

/// What the operations read: each load's fp16 conversions and fp32 lanes
/// (a coordinate), the look-up's two result words, and where each uniform
/// dword is in Mesa's block (a highp shader's fp32 uniform words).
pub(super) struct Leaves {
    /// Each lane's conversion: a pair's register at both of its lanes.
    pub(super) conv: [[Option<u16>; 4]; MAX_VARYINGS],
    /// The lanes read as the high half of their pair's register ([`conv_lane`]).
    pub(super) conv_hi: [u8; MAX_VARYINGS],
    /// The pairs converted with their odd lane low ([`Conversions::swap`]).
    pub(super) conv_swap: [u8; MAX_VARYINGS],
    pub(super) raw: [[Option<u16>; 4]; MAX_VARYINGS],
    /// Each look-up's words ([`Fs::look_ups`]): two fp16 pairs, or four
    /// fp32 lanes.
    pub(super) tex: [[Option<u16>; 4]; MAX_LOOK_UPS],
    pub(super) ubo: UboLayout,
    /// The run-time indexed element's two words ([`ubo_load`]).
    pub(super) ubo_words: [Option<u16>; 2],
    /// Each float array read's byte offset ([`ubo_offset`]) and loaded
    /// half ([`ubo_fetch`]).
    pub(super) ubo_off: [Option<u16>; MAX_UBO_READS],
    pub(super) ubo_half: [Option<u16>; MAX_UBO_READS],
    /// Each vec4 array read's loaded lanes in a highp shader
    /// ([`super::super::select::vec4_fetch`]), by its place in [`Fs::ubo_idx`].
    pub(super) ubo_lanes: [[Option<u16>; 4]; MAX_UBO_READS],
    /// Each size query's first two descriptor words ([`Kind::TexDesc`] at
    /// byte 0, [`tex_desc`]; by its place in [`Fs::sizes`]): one register
    /// read as both when only the null test's half is loaded.
    pub(super) desc: [[Option<u16>; 2]; MAX_SIZE_QUERIES],
    /// The narrowed position's word ([`Leaf::Frag`], [`frag16`]).
    pub(super) frag: Option<u16>,
    /// Its x and y each narrowed alone ([`Leaf::FragLane`], [`frag16_lanes`]).
    pub(super) frag_lanes: [Option<u16>; 2],
}

/// The read of a vec4 array element at a run-time index, as Mesa's BIR has
/// it for the fp16 block (tools/mali/testdata/uniidx_i.expect.json,
/// docs/notes/mali-uniform-index.md): the byte offset `index << 3` (the
/// element's two words; `LSHIFT_OR.i32 r2, u2.w0, 0x3020100.b3, 0x0`, the
/// pushed int word shifted by the table's byte, which `va_repair_fau`
/// moves to a register), then `LD_PKA.i64 @r2:r3, r2, 0x0` from UBO 0 (the
/// mode descriptor the constant 0), split into its two words. The array
/// starts the block (its byte offset is the shift alone; any other base has
/// no reference and is refused at the walk, [`MaliError::UniformIndexed`]).
///
/// `high`: only the element's second word is read, whole, by the colour
/// store (`fcols[fidx].ba`). Mesa loads the components read
/// (`nir_opt_shrink_vectors` narrows the `load_ubo` to `.zw`, the offset
/// `iadd`ed by their four bytes): `IADD_IMM.i32 r1, r1^, #0x4` then
/// `LD_PKA.i32 @r1, r1^, 0x0`, one word (sweep128_uniidxj.expect.json,
/// gl_test case 128; docs/notes/mali-sweep-shrink.md).
pub(super) fn ubo_load(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    lv: &mut Leaves,
    rows: &mut u128,
    high: bool,
) -> Result<(), MaliError> {
    if f.nubo != 1 {
        return Err(MaliError::Defect(Defect::IrIndex));
    }
    let nd = f.nir.nodes[f.ubo_idx[0] as usize];
    let Kind::UniformIdx { dword, comps, .. } = nd.kind else { return Err(MaliError::Defect(Defect::IrIndex)) };
    if lv.ubo.word(dword) != Some(0) {
        return Err({ std::eprintln!("CFTRACE UniformIndexed {}:{}", file!(), line!()); MaliError::UniformIndexed });
    }
    /* the index: the int uniform's pushed word */
    let idx = match nd.src[0] {
        Val::Lane(i, 0) => match f.nir.nodes[i as usize].kind {
            Kind::Uniform { dword: d, .. } => {
                let base = lv.ubo.word(d).ok_or(MaliError::Defect(Defect::IrIndex))?;
                Src::of(Idx::Ubo { base, comp: 0 })
            }
            _ => return Err({ std::eprintln!("CFTRACE UniformIndexed {}:{}", file!(), line!()); MaliError::UniformIndexed }),
        },
        _ => return Err({ std::eprintln!("CFTRACE UniformIndexed {}:{}", file!(), line!()); MaliError::UniformIndexed }),
    };
    /* the element's bytes: two fp16 components a word */
    let words = u32::from(comps).div_ceil(2);
    let shift = (4 * words).trailing_zeros();
    if words != 2 || 4 * words != 1 << shift {
        return Err({ std::eprintln!("CFTRACE UniformIndexed {}:{}", file!(), line!()); MaliError::UniformIndexed });
    }
    let off = row(p, rows, Row { op: Alu::Ishl, bits: 32, width: 1 }, &[idx, Src::of(Idx::Const(shift))])?;
    if high {
        let s = [Src::of(Idx::Const(4)), Src::ssa(off)];
        let off = row(p, rows, Row { op: Alu::Iadd, bits: 32, width: 1 }, &s)?;
        let ld = alu(p, Op::LdPka { words: 1, half: false }, &[Src::ssa(off), Src::of(Idx::Const(0))])?;
        lv.ubo_words = [None, Some(ld)];
        return Ok(());
    }
    let ld = alu(p, Op::LdPka { words: words as u8, half: false }, &[Src::ssa(off), Src::of(Idx::Const(0))])?;
    let w = split(p, ld, words as usize)?;
    lv.ubo_words = [Some(w[0]), Some(w[1])];
    Ok(())
}

/// The byte offset of float array read `k` (case108_uniidx,
/// docs/notes/mali-uniform-arrays.md): NIR's `ishl idx, 2` (one dword an
/// element: `LSHIFT_OR.i32 r1, u2.w0, 0x3020100.b2, 0x0`), then `iadd
/// base, that` for an array past the block's first word (`IADD_IMM.i32 r1,
/// r1^, #0x10` after `va_fuse_add_imm`); the index the int uniform's pushed
/// word.
pub(super) fn ubo_offset(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    k: usize,
    lv: &mut Leaves,
    rows: &mut u128,
) -> Result<(), MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    let n = *f.ubo_idx.get(k).ok_or(defect)?;
    let nd = f.nir.nodes[n as usize];
    let Kind::UniformIdx { dword, comps, .. } = nd.kind else { return Err(defect) };
    let base = lv.ubo.word(dword).ok_or(defect)?;
    /* an fp16 element of one or two lanes is a word, of three or four two
     * (`LSHIFT_OR.i32 r1, u2.w0, r0.b33, 0x0`, deqp_uniarray_dyn_vec4_fs) */
    let shift = if comps <= 2 { 2 } else { 3 };
    let idx = match nd.src[0] {
        Val::Lane(i, 0) => match f.nir.nodes[i as usize].kind {
            Kind::Uniform { dword: d, .. } => Src::of(Idx::Ubo { base: lv.ubo.word(d).ok_or(defect)?, comp: 0 }),
            _ => return Err({ std::eprintln!("CFTRACE UniformIndexed {}:{}", file!(), line!()); MaliError::UniformIndexed }),
        },
        _ => return Err({ std::eprintln!("CFTRACE UniformIndexed {}:{}", file!(), line!()); MaliError::UniformIndexed }),
    };
    let mut off = row(p, rows, Row { op: Alu::Ishl, bits: 32, width: 1 }, &[idx, Src::of(Idx::Const(shift))])?;
    if base > 0 {
        let s = [Src::of(Idx::Const(4 * u32::from(base))), Src::ssa(off)];
        off = row(p, rows, Row { op: Alu::Iadd, bits: 32, width: 1 }, &s)?;
    }
    lv.ubo_off[k] = Some(off);
    Ok(())
}

/// Float array read `k`'s load at its offset ([`ubo_offset`]): `LD_PKA.i16`
/// of UBO 0, the element's fp16 half into the low half of a register.
pub(super) fn ubo_fetch(p: &mut Prog<'_>, f: &Fs<'_>, k: usize, lv: &mut Leaves) -> Result<(), MaliError> {
    let off = lv.ubo_off.get(k).copied().flatten().ok_or(MaliError::Defect(Defect::IrIndex))?;
    let comps = f.ubo_idx.get(k).map_or(1, |&n| f.ubo_comps(n));
    let s = [Src::ssa(off), Src::of(Idx::Const(0))];
    match comps {
        1 => lv.ubo_half[k] = Some(alu(p, Op::LdPka { words: 1, half: true }, &s)?),
        /* a vec2's fp16 pair, `LD_PKA.i32`; a vec3's six bytes, `LD_PKA.i48`
         * (two registers, the z in the second's low half); a vec4's eight,
         * `LD_PKA.i64` (deqp_uniarray_dyn_vec{2,3,4}_fs) */
        2 => lv.ubo_lanes[k][0] = Some(alu(p, Op::LdPka { words: 1, half: false }, &s)?),
        3 | 4 => {
            let ld = alu(p, Op::LdPka { words: 2, half: comps == 3 }, &s)?;
            let w = split(p, ld, 2)?;
            lv.ubo_lanes[k][0] = Some(w[0]);
            lv.ubo_lanes[k][1] = Some(w[1]);
        }
        _ => return Err(MaliError::Defect(Defect::IrIndex)),
    }
    Ok(())
}

/// Load `k` at its byte offset, then its conversions in lane order: a
/// converted pair (`V2F32_TO_V2F16`), or a lane alone (`FADD.f32` to a
/// half), the `f2f16` rows. A coordinate's lanes stay fp32.
pub(super) fn convert(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    k: usize,
    form: &[[Option<bool>; 4]; MAX_VARYINGS],
    order: Option<&[u8; 4]>,
    lv: &mut Leaves,
    rows: &mut u128,
) -> Result<(), MaliError> {
    load(p, f, k, lv)?;
    /* in `order` ([`conversion_order`]), else in lane order */
    let mut starts = [NO_LANE; 4];
    match order {
        Some(o) => starts = *o,
        None => {
            let (mut c, mut n) = (0, 0);
            while c < f.varyings[k].comps as usize {
                if let Some(pair) = form[k][c] {
                    starts[n] = c as u8;
                    n += 1;
                    c += if pair { 2 } else { 1 };
                } else {
                    c += 1;
                }
            }
        }
    }
    for &c in starts.iter().take_while(|&&c| c != NO_LANE) {
        conversion(p, f, k, c, form, lv, rows)?;
    }
    Ok(())
}

/// Load `k` (`LD_VAR_BUF_IMM`, or `LD_VAR_SPECIAL` for gl_PointCoord and
/// gl_FragCoord.z) and its lanes split, once.
pub(super) fn load(p: &mut Prog<'_>, f: &Fs<'_>, k: usize, lv: &mut Leaves) -> Result<(), MaliError> {
    if lv.raw[k][0].is_some() {
        return Ok(());
    }
    let v = f.varyings[k];
    let ld = p.temp()?;
    let op = match v.location {
        POINT_COORD => Op::LdVarSpecialF32 { name: VaryingName::Point, vecsize: v.comps },
        FRAG_Z => Op::LdVarSpecialF32 { name: VaryingName::FragZ, vecsize: v.comps },
        _ => Op::LdVarBufImmF32 { index: v.offset as u8, vecsize: v.comps, flat: v.flat },
    };
    /* a flat load reads no barycentric (`bi_emit_load_vary`: the source
     * is zero, varyconst_117_uniidxf.expect.json's `.src_flat32 ..., 0x0`) */
    let at = if v.flat { Idx::Lut(0) } else { Idx::Reg(61) };
    p.push(Ins::new(op, &[Dest::ssa(ld)], &[Src::of(at)]))?;
    /* a load of one component has no `SPLIT`: `bi_emit_split_i32` makes a
     * `MOV.i32` of it (bifrost_compile.c:166-167), which copy propagation
     * removes before the scheduler sees the block, so the load's reader
     * hangs on the load itself in `bi_pressure_schedule`'s DAG
     * (deqp_uniarray_api_float: the scheduler takes the load, whose value
     * dies there, before the compare, `FCMP_OR.v2f16.lt.m1`, then
     * `LD_VAR_BUF_IMM.f32`, `FADD.f32 r1.h0`; with a `SPLIT` between the
     * load and its conversion the compare ties with it and goes first) */
    if v.comps == 1 {
        lv.raw[k][0] = Some(ld);
        return Ok(());
    }
    let lanes = split(p, ld, v.comps as usize)?;
    for c in 0..v.comps as usize {
        lv.raw[k][c] = Some(lanes[c]);
    }
    Ok(())
}

/// The fp16 conversion of load `k` whose first lane is `c`: the aligned
/// pair `c`, `c + 1` as one (`V2F32_TO_V2F16`) when `form` says so, else
/// lane `c` alone (`FADD.f32 .h0`); the load made first if it is not yet.
pub(super) fn conversion(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    k: usize,
    c: u8,
    form: &[[Option<bool>; 4]; MAX_VARYINGS],
    lv: &mut Leaves,
    rows: &mut u128,
) -> Result<(), MaliError> {
    load(p, f, k, lv)?;
    let c = c as usize;
    let comps = f.varyings[k].comps as usize;
    let lane = |c: usize| lv.raw[k].get(c).copied().flatten().ok_or(MaliError::Defect(Defect::IrIndex));
    match form[k].get(c).copied().flatten() {
        /* a pair whose odd lane is low ([`Conversions::swap`]) */
        Some(true) if lv.conv_swap[k] & 1 << (c & !1) != 0 && (c | 1) < comps => {
            let (lo, hi) = (c | 1, c & !1);
            let s = [Src::ssa(lane(lo)?), Src::ssa(lane(hi)?)];
            let r = row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &s)?;
            lv.conv[k][lo] = Some(r);
            lv.conv[k][hi] = Some(r);
            lv.conv_hi[k] |= 1 << hi;
        }
        Some(true) if c + 1 < comps => {
            let s = [Src::ssa(lane(c)?), Src::ssa(lane(c + 1)?)];
            let r = row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &s)?;
            lv.conv[k][c] = Some(r);
            lv.conv[k][c + 1] = Some(r);
            lv.conv_hi[k] |= 1 << (c + 1);
        }
        Some(false) => {
            let s = [Src::ssa(lane(c)?)];
            lv.conv[k][c] = Some(row(p, rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &s)?);
        }
        _ => return Err(MaliError::Defect(Defect::IrIndex)),
    }
    Ok(())
}

/// No lane: the end of a load's conversion order ([`convert`]).
pub(super) const NO_LANE: u8 = u8::MAX;

/// The fp32 bias of look-up `x` ([`TexLookup::bias`], [`bias_taken`]), or
/// None: a varying's lane, the load's raw word ([`bias_lane`]); a mediump
/// uniform's half widened (`F16_TO_F32 r0, u4.w0.h0`), a row before the
/// look-up's descriptor, as the bias argument's `f2f32` is an instruction
/// before the look-up while `va_lower_tex` builds the descriptor and the
/// 8.8 chain at the look-up (pan_nir_lower_tex.c:805, :827, :936-937);
/// two raw lanes' fp32 sum or product, a row on the loads' words
/// ([`bias_pair`]); an fp16 tree, `widened` (the caller's `F16_TO_F32` of
/// its lane, [`bias_fp16`]); or a constant, as it is ([`bias_word`] folds
/// it).
/// The uniform's fp32 word, live across the cube ops, makes the order's
/// peak pressure 7 against the scheduler's 6, so `bi_pressure_schedule`
/// keeps its own order, `CUBEFACE2_V9` first (fstex_cubebias_uni.expect
/// .json; the place is read from these bytes, not from a Mesa IR dump).
/// varyconst_101_cubebias's order is the scheduler's either way.
pub(super) fn bias_src(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    x: u8,
    lv: &Leaves,
    rows: &mut u128,
    ubo: &UboLayout,
    widened: Option<Src>,
) -> Result<Option<Src>, MaliError> {
    let defect = MaliError::Defect(Defect::IrIndex);
    let t = f.look_ups().get(x as usize).copied().ok_or(defect)?;
    let raw = |(loc, c): (u8, u8)| -> Result<Src, MaliError> {
        let (k, l) = index(f, loc, c)?;
        lv.raw[k as usize][l as usize & 3].map(Src::ssa).ok_or(defect)
    };
    match t.bias {
        Val::Undef => return Ok(None),
        Val::Const(c) => return Ok(Some(Src::of(Idx::Const(c)))),
        _ => {}
    }
    if let Some(l) = bias_lane(f, t.bias) {
        return raw(l).map(Some);
    }
    if let Some((op, [a, b])) = bias_pair(f, t.bias) {
        let s = [raw(a)?, raw(b)?];
        return Ok(Some(Src::ssa(row(p, rows, Row { op, bits: 32, width: 1 }, &s)?)));
    }
    if bias_fp16(f, t.bias) {
        return widened.map(Some).ok_or(defect);
    }
    let d = f.uniform_dword(t.bias).ok_or(defect)?;
    let (w, half, base) = ubo.half(d).ok_or(MaliError::FsUniform)?;
    let swz = if half == 0 { Swz::H00 } else { Swz::H11 };
    let u = Src::of(Idx::Ubo { base, comp: (w - base) as u8 }).swz(swz);
    Ok(Some(Src::ssa(row(p, rows, Row { op: Alu::F2f32, bits: 32, width: 1 }, &[u])?)))
}

/// The bias word of a `COMPUTED_BIAS` look-up: `build_lod_bias_clamp`'s
/// `build_sfixed_8_8` of the fp32 bias `b` as rows (`FMA.f32 .clamp_m1_1`
/// by 1/16, `FMA.f32` by 4096, `F32_TO_S32.rtz`, `U16_TO_U32 .h0`;
/// pan_nir_lower_tex.c:144-149), the last staging word. A constant bias is
/// the chain folded, one word the constant passes push
/// (deqp_fmaloc_tk_rnd_bias: `MOV.i32 r2, u2.w0` of `0x00000400`, 4.0).
pub(super) fn bias_word(p: &mut Prog<'_>, rows: &mut u128, b: Src) -> Result<Src, MaliError> {
    if let Src { idx: Idx::Const(c), .. } = b {
        return Ok(Src::of(Idx::Const(sfixed_8_8(c))));
    }
    let mut r = |op: Alu, bits: u8, s: &[Src]| -> Result<Src, MaliError> {
        Ok(Src::ssa(row(p, rows, Row { op, bits, width: 1 }, s)?))
    };
    let l = r(Alu::Fmul, 32, &[b, Src::of(Idx::Const(nir::LOD_DIV16))])?;
    let l = r(Alu::Fclamp(clamp::M1_1), 32, &[l])?;
    let l = r(Alu::Fmul, 32, &[l, Src::of(Idx::Const(nir::LOD_8_8))])?;
    let l = r(Alu::F2i, 16, &[l])?;
    r(Alu::U2u32, 32, &[l])
}

/// `pack_32_2x16(build_sfixed_8_8(x), 0)` of the fp32 constant `x` as NIR's
/// constant folding makes it: `fsat_signed(x * (1/16))`, by 4096, `f2i16`
/// (toward zero), the low half (pan_nir_lower_tex.c:138-149). A NaN is 0,
/// as `fsat_signed`'s `fmin(fmax(..))` of it.
pub(super) fn sfixed_8_8(x: u32) -> u32 {
    let d = f32::from_bits(x) * f32::from_bits(nir::LOD_DIV16);
    let d = if d.is_nan() { 0.0 } else { d.clamp(-1.0, 1.0) };
    let v = (d * f32::from_bits(nir::LOD_8_8)) as i16;
    u32::from(v as u16)
}

/// Look-up `j` (`bi_emit_tex_valhall`): the coordinate's two fp32 lanes
/// collected as the staging words, the handle's two words (its descriptor
/// index's, [`tex_handle`]), the result split into its words: two fp16
/// pairs, or four fp32 lanes when the texels are stored to a highp local
/// ([`Fs::look_ups`]; the register format `.32` and four destination
/// registers, `bi_count_write_registers`).
pub(super) fn tex(
    p: &mut Prog<'_>,
    f: &Fs<'_>,
    j: usize,
    lv: &mut Leaves,
    computed: Option<&[Src]>,
) -> Result<(), MaliError> {
    let t = f.look_ups().get(j).copied().ok_or(MaliError::Defect(Defect::IrIndex))?;
    let k = t.load;
    let f16 = f.tex_f16(j);
    /* the staging sources: the coordinate's lanes as loaded, or its two
     * constants (`bi_src_index` of the `load_const`, which the constant
     * passes make FAU words and `bi_lower_vector` moves into the staging
     * registers: tex_coord_const.expect.json's `MOV.i32 r0, u2.w0`,
     * `MOV.i32 r1, u2.w0`) */
    let mut staging = [Src::NULL; 3];
    let n = match (t.coord, k) {
        (TexCoord::Varying(_), Some(k)) => {
            let lane = |c: usize| lv.raw[k as usize][c & 3].ok_or(MaliError::Defect(Defect::IrIndex));
            let x = usize::from(t.load_lane);
            staging[..2].copy_from_slice(&[Src::ssa(lane(x)?), Src::ssa(lane(x + 1)?)]);
            /* a bias's word third (`@r0:r1:r2`, deqp_texlook_tf_2d_bias) */
            match computed {
                Some(&[b]) if t.bias != Val::Undef => {
                    staging[2] = b;
                    3
                }
                _ => 2,
            }
        }
        (TexCoord::Const(x, y), None) => {
            staging[..2].copy_from_slice(&[Src::of(Idx::Const(x)), Src::of(Idx::Const(y))]);
            2
        }
        /* a computed coordinate (or a cube's descriptor and level): its
         * values as selected (the caller's) */
        (TexCoord::Computed, None) => {
            let c = computed.ok_or(MaliError::Defect(Defect::IrIndex))?;
            staging.get_mut(..c.len()).ok_or(MaliError::Defect(Defect::IrIndex))?.copy_from_slice(c);
            c.len()
        }
        _ => return Err(MaliError::Defect(Defect::IrIndex)),
    };
    let sr = alu(p, Op::Collect, &staging[..n])?;
    /* a cube's level mode follows the call (`EXPLICIT` or `ZERO_LOD`,
     * pan_nir_lower_tex.c:927-937), its dimension `cube`; a 2D, 2D array
     * or 3D look-up here is `texture`'s computed level, `textureLod(..,
     * 0.0)`'s level 0, or `texelFetch`'s */
    let plain = match (t.array, t.d3) {
        (true, _) => super::super::bir::TexDim::D2Array,
        (_, true) => super::super::bir::TexDim::D3,
        _ => super::super::bir::TexDim::D2,
    };
    let (lod, dim) = match t.cube {
        None if t.fetch => (super::super::bir::LodMode::Fetch, plain),
        None if t.zero => (super::super::bir::LodMode::Zero, plain),
        None if t.bias != Val::Undef => (super::super::bir::LodMode::ComputedBias, plain),
        Some(_) if t.bias != Val::Undef => (super::super::bir::LodMode::ComputedBias, super::super::bir::TexDim::Cube),
        Some(Cube { lod: CubeLod::Explicit }) => {
            (super::super::bir::LodMode::Explicit, super::super::bir::TexDim::Cube)
        }
        Some(Cube { lod: CubeLod::Zero }) => (super::super::bir::LodMode::Zero, super::super::bir::TexDim::Cube),
        Some(Cube { lod: CubeLod::Computed }) => {
            (super::super::bir::LodMode::Computed, super::super::bir::TexDim::Cube)
        }
        None => (super::super::bir::LodMode::Computed, plain),
    };
    let tail = (1u8 << (8 - t.lanes.leading_zeros())) - 1;
    let mask = tex_mask(&t, f16);
    let op = Op::TexSingle { sr_count: n as u8, mask, f16, skip: false, lod, dim, shadow: t.shadow };
    let srcs = [Src::ssa(sr), Src::of(Idx::Const(tex_handle(t.index.into()))), Src::of(Idx::Const(0))];
    let r = alu(p, op, &srcs)?;
    let words = lv.tex.get_mut(j).ok_or(MaliError::Defect(Defect::IrIndex))?;
    *words = [None; 4];
    /* fp16 texels of whole aligned pairs past a gap (`.ba`): the pairs'
     * words in mask order, each at its pair's index (deqp_unitype_fsivec4's
     * `texture2D(..).zw`, `TEX_SINGLE .. .16.ba` of one register) */
    if f16 && !t.array && mask != tail && aligned_pairs(mask) {
        let n = mask.count_ones() as usize / 2;
        let w = if n == 1 { [r; 4] } else { split(p, r, n)? };
        let mut k = 0;
        for (h, x) in words.iter_mut().enumerate().take(2) {
            if mask >> (2 * h) & 3 == 3 {
                *x = Some(w[k]);
                k += 1;
            }
        }
        return Ok(());
    }
    /* fp16 texels packed two a register in mask order (`bi_make_vec_to`'s
     * channels, bifrost_compile.c:3563-3573): the fetch's `.a` alone is
     * the low half of its one register */
    if f16 && mask != tail {
        let n = (mask.count_ones() as usize).div_ceil(2);
        let w = if n == 1 { [r; 4] } else { split(p, r, n)? };
        for (i, x) in words.iter_mut().enumerate().take(n) {
            *x = Some(w[i]);
        }
        return Ok(());
    }
    /* a prefix of texels: the result's words in order (`bi_emit_cached_split`
     * of `bitcount(mask) * bit_size`, bifrost_compile.c:3563: one word is
     * not split, texmore_48's `.r` and `.b`) */
    if mask == tail {
        let chans = mask.count_ones() as usize;
        let n = if f16 { chans.div_ceil(2) } else { chans };
        let w = if n == 1 { [r; 4] } else { split(p, r, n)? };
        for (i, x) in w.iter().enumerate().take(n) {
            words[i] = Some(*x);
        }
        return Ok(());
    }
    let n = mask.count_ones() as usize;
    let w = if n == 1 { [r; 4] } else { split(p, r, n)? };
    let mut k = 0;
    for (c, x) in words.iter_mut().enumerate() {
        if mask & (1 << c) != 0 {
            *x = Some(w[k]);
            k += 1;
        }
    }
    Ok(())
}
