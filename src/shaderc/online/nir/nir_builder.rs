// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.h
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (nir_scalar_chase_movs)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_builder.h)
// Upstream-Copyright: Copyright (C) 2014 Intel Corporation (nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! nir_builder.h's helpers that the IO steps share (io_vs.rs, io_fs.rs):
//! swizzles and channels, vectors, integer immediates, variable loads and
//! stores, and `nir_shader_intrinsics_pass`. Each is the Mesa function of
//! its name.

use super::*;

/// `nir_mov_alu` (nir_builder.h:737-768): the def itself when the swizzle
/// is the identity over all its components; with the builder's
/// `constant_fold_alu`, a constant's swizzled values as a new constant
/// (:749-758). The `mov` takes `src` as it is (`mov->src[0] = src`), its
/// swizzle past the source's components included, without the clamp of
/// `nir_build_alu`.
pub fn mov_alu(b: &mut Builder, src: AluSrc, num_components: u8) -> Result<DefId, MaliError> {
    if b.sh.def(src.def).comps == num_components && (0..num_components).all(|i| src.swizzle[i as usize] == i) {
        return Ok(src.def);
    }
    let si = b.sh.def_instr(src.def);
    if b.constant_fold_alu && matches!(b.sh.instr(si).kind, Kind::LoadConst { .. }) {
        let mut dest = [0u64; 16];
        for (i, v) in dest.iter_mut().enumerate().take(num_components as usize) {
            *v = b.sh.const_values(si)[src.swizzle[i] as usize];
        }
        let bits = b.sh.def(src.def).bits;
        return b.load_const(bits, &dest[..num_components as usize]);
    }
    /* nir_alu_instr_create and nir_builder_instr_insert (:760-767): the
     * builder's fold leaves this mov alone (its source is not a constant,
     * and should_fold_bcsel refuses a mov). */
    let d = b.alu_comps(NirOp::Mov, num_components, &[src])?;
    let s = b.sh.instr_src(b.sh.def_instr(d), 0);
    b.sh.set_src_swizzle(s, src.swizzle)?;
    Ok(d)
}

/// `nir_swizzle` (nir_builder.h:780-797): the swizzle past `swiz` is 0
/// (`NIR_SRC_INIT`).
pub fn swizzle(b: &mut Builder, src: DefId, swiz: &[u8]) -> Result<DefId, MaliError> {
    let n = swiz.len() as u8;
    let identity = swiz.iter().enumerate().all(|(i, &s)| s == i as u8);
    if n == b.sh.def(src).comps && identity {
        return Ok(src);
    }
    let mut alu_src = AluSrc { def: src, swizzle: [0; 16] };
    alu_src.swizzle[..swiz.len()].copy_from_slice(swiz);
    mov_alu(b, alu_src, n)
}

/// `nir_vec_scalars` (nir_builder.c:402-425): a `vecN` (a `mov` of one)
/// of the scalars `(def, comp)`, its bit size the first one's, inserted
/// as it is (no constant folding).
pub fn vec_scalars(b: &mut Builder, comps: &[(DefId, u8)]) -> Result<DefId, MaliError> {
    let n = comps.len();
    let op = op_vec(n as u32).ok_or(MaliError::Arithmetic)?;
    let mut srcs = [AluSrc::from(comps[0].0); 16];
    for (src, &(def, comp)) in srcs.iter_mut().zip(comps) {
        *src = AluSrc::swz(def, &[comp]);
    }
    let bits = b.sh.def(comps[0].0).bits;
    let i = b.sh.alu_create(op, &srcs[..n], n as u8, bits)?;
    b.insert(i)?;
    Ok(b.sh.instr(i).def)
}

/// `nir_def_rewrite_uses_with_alu_src` (nir_builder.c:427-456): every use
/// of `def` reads `src` instead. An ALU use takes the swizzle through
/// `src`'s; any other use (an `if` too) reads one `mov` of `src`, made at
/// the cursor for the first of them. Returns that `mov`.
pub fn def_rewrite_uses_with_alu_src(b: &mut Builder, def: DefId, src: AluSrc) -> Result<Option<DefId>, MaliError> {
    let num_components = b.sh.def(def).comps;
    /* nir_alu_src_is_trivial_ssa (nir.c:651-659) */
    if b.sh.def(src.def).comps == num_components && (0..num_components).all(|i| src.swizzle[i as usize] == i) {
        b.sh.def_rewrite_uses(def, src.def);
        return Ok(None);
    }
    let mut mov = None;
    let mut s = b.sh.first_use(def);
    while !s.is_none() {
        let next = b.sh.next_use(s);
        let alu_use = match b.sh.src_parent(s) {
            Parent::Instr(user) => matches!(b.sh.instr(user).kind, Kind::Alu { .. }),
            Parent::If(_) => false,
        };
        if alu_use {
            let old = b.sh.src(s).swizzle;
            let mut swizzle = old;
            for (c, &o) in swizzle.iter_mut().zip(old.iter()) {
                *c = src.swizzle[o as usize];
            }
            b.sh.set_src_swizzle(s, swizzle)?;
            b.sh.src_rewrite(s, src.def);
        } else {
            let m = match mov {
                Some(m) => m,
                None => {
                    let m = mov_alu(b, src, num_components)?;
                    mov = Some(m);
                    m
                }
            };
            b.sh.src_rewrite(s, m);
        }
        s = next;
    }
    Ok(mov)
}

/// `nir_channel`.
pub fn channel(b: &mut Builder, src: DefId, c: u8) -> Result<DefId, MaliError> {
    swizzle(b, src, &[c])
}

/// `nir_channels`: the components of `mask`, in order.
pub fn channels(b: &mut Builder, src: DefId, mask: u32) -> Result<DefId, MaliError> {
    let mut swz = [0u8; 16];
    let mut n = 0;
    for i in 0..16u8 {
        if mask & (1 << i) != 0 {
            swz[n] = i;
            n += 1;
        }
    }
    swizzle(b, src, &swz[..n])
}

/// `nir_trim_vector` (nir_builder.h:1609-1616).
pub fn trim_vector(b: &mut Builder, src: DefId, n: u8) -> Result<DefId, MaliError> {
    if b.sh.def(src).comps == n {
        return Ok(src);
    }
    channels(b, src, (1 << n) - 1)
}

/// `nir_pad_vector` (nir_builder.h:1622-1637): `src` padded to `n`
/// components with one undef of its size.
pub fn pad_vector(b: &mut Builder, src: DefId, n: u8) -> Result<DefId, MaliError> {
    let have = b.sh.def(src).comps;
    if have == n {
        return Ok(src);
    }
    let bits = b.sh.def(src).bits;
    let undef = b.undef(1, bits)?;
    let mut comps = [(undef, 0u8); 16];
    for (i, c) in comps.iter_mut().enumerate().take(have as usize) {
        *c = (src, i as u8);
    }
    vec_scalars(b, &comps[..n as usize])
}

/// `nir_resize_vector` (nir_builder.h:1680-1687).
pub fn resize_vector(b: &mut Builder, src: DefId, n: u8) -> Result<DefId, MaliError> {
    if b.sh.def(src).comps < n {
        pad_vector(b, src, n)
    } else {
        trim_vector(b, src, n)
    }
}

/// `nir_shift_channels` (nir_builder.h:1694-1713): `src`'s channels
/// moved up by `shift` in a value of `n` components, an undef in each
/// channel past them.
pub fn shift_channels(b: &mut Builder, src: DefId, shift: u8, n: u8) -> Result<DefId, MaliError> {
    if shift == 0 {
        return resize_vector(b, src, n);
    }
    let (have, bits) = (b.sh.def(src).comps, b.sh.def(src).bits);
    let mut chan = [DefId::NONE; 4];
    for (i, c) in chan.iter_mut().enumerate().take(n as usize) {
        *c = match (i as u8).checked_sub(shift) {
            Some(k) if k < have => channel(b, src, k)?,
            _ => b.undef(1, bits)?,
        };
    }
    vec(b, &chan[..n as usize])
}

/// `nir_vec` (nir_builder.h:728-731): `nir_op_vec(n)`, a `mov` for one.
pub fn vec(b: &mut Builder, comps: &[DefId]) -> Result<DefId, MaliError> {
    /* Up to a vec4: the sources below are an array of four. */
    if comps.len() > 4 {
        return Err(MaliError::Arithmetic);
    }
    let op = op_vec(comps.len() as u32).ok_or(MaliError::Arithmetic)?;
    let mut srcs = [AluSrc::from(comps[0]); 4];
    for (k, &d) in comps.iter().enumerate() {
        srcs[k] = d.into();
    }
    b.alu(op, &srcs[..comps.len()])
}

/// `nir_pack_bits` (nir_builder.h:1422-1462): the components of `src` made
/// one value of `dest_bits` bits, low component in the low bits. Refused
/// in the name of `pass`: a form whose opcode is outside `REACHABLE`
/// (`pack_64_4x16`, the 8-bit packs) and the shift-and-or loop for the
/// sizes without an opcode.
pub fn pack_bits(b: &mut Builder, src: DefId, dest_bits: u32, pass: &'static str) -> Result<DefId, PassError> {
    let (bits, comps) = (b.sh.def(src).bits as u32, b.sh.def(src).comps as u32);
    debug_assert_eq!(bits * comps, dest_bits);
    let op = match (dest_bits, bits) {
        (32, 32) => return Ok(src),
        (32, 16) => NirOp::Pack32_2x16,
        (64, 32) => NirOp::Pack64_2x32,
        (64, 16) => {
            return Err(PassError::Refused {
                pass,
                shape: "nir_pack_bits of 16-bit parts into 64 bits (pack_64_4x16 is outside REACHABLE)",
            })
        }
        _ => {
            return Err(PassError::Refused {
                pass,
                shape: "nir_pack_bits of 8-bit parts or of a size without a pack opcode",
            })
        }
    };
    Ok(b.alu(op, &[src.into()])?)
}

/// `nir_unpack_bits` (nir_builder.h:1464-1517): the one component `src`
/// split into components of `dest_bits` bits, low bits first. Refused in
/// the name of `pass`: a form whose opcode is outside `REACHABLE`
/// (`unpack_64_2x32`, the 8-bit unpacks) and the shift loop for the sizes
/// without an opcode.
pub fn unpack_bits(b: &mut Builder, src: DefId, dest_bits: u32, pass: &'static str) -> Result<DefId, PassError> {
    debug_assert_eq!(b.sh.def(src).comps, 1);
    let op = match (b.sh.def(src).bits as u32, dest_bits) {
        (32, 32) => return Ok(src),
        (32, 16) => NirOp::Unpack32_2x16,
        (64, 16) => NirOp::Unpack64_4x16,
        (64, 32) => {
            return Err(PassError::Refused {
                pass,
                shape: "nir_unpack_bits of 64 bits into 32-bit parts (unpack_64_2x32 is outside REACHABLE)",
            })
        }
        _ => {
            return Err(PassError::Refused {
                pass,
                shape: "nir_unpack_bits into 8-bit parts or of a size without an unpack opcode",
            })
        }
    };
    Ok(b.alu(op, &[src.into()])?)
}

/// `nir_extract_bits` (nir_builder.h:1533-1595): the bits
/// `[first_bit, first_bit + n * dest_bits)` of the sources taken as one
/// blob, as `n` components of `dest_bits` bits. Each piece of the common
/// bit size (the smallest of the destination's, the sources' and the
/// first bit's alignment) is a channel of its source, unpacked
/// ([`unpack_bits`]) when the source's components are wider; the pieces
/// are packed ([`pack_bits`]) into components when the destination's are
/// wider, then put together by `nir_vec`. Refused in the name of the
/// calling pass `pass` where `nir_pack_bits` or `nir_unpack_bits` would
/// build an opcode outside `REACHABLE`, and for a vector of more than
/// four components (the builder's `nir_vec` stops at four).
pub fn extract_bits(
    b: &mut Builder,
    srcs: &[DefId],
    first_bit: u32,
    n: u32,
    dest_bits: u32,
    pass: &'static str,
) -> Result<DefId, PassError> {
    let num_bits = n * dest_bits;
    let mut common = dest_bits;
    for &s in srcs {
        common = common.min(b.sh.def(s).bits as u32);
    }
    if first_bit > 0 {
        common = common.min(1 << first_bit.trailing_zeros());
    }
    /* Mesa asserts common_bit_size >= 8 and NIR_MAX_VEC_COMPONENTS * 8
     * pieces at most */
    let mut pieces = [DefId::NONE; 128];
    if common < 8 || (num_bits / common) as usize > pieces.len() {
        return Err(PassError::Refused { pass, shape: "nir_extract_bits of 1-bit values or of more than 128 pieces" });
    }
    if n > 4 || dest_bits / common > 4 {
        return Err(PassError::Refused { pass, shape: "nir_extract_bits into a vector of more than four components" });
    }
    let (mut src_idx, mut src_start, mut src_end) = (usize::MAX, 0u32, 0u32);
    for (i, c) in pieces.iter_mut().enumerate().take((num_bits / common) as usize) {
        let bit = first_bit + i as u32 * common;
        while bit >= src_end {
            src_idx = src_idx.wrapping_add(1);
            let s = srcs[src_idx];
            src_start = src_end;
            src_end += b.sh.def(s).bits as u32 * b.sh.def(s).comps as u32;
        }
        let rel = bit - src_start;
        let src = srcs[src_idx];
        let src_bits = b.sh.def(src).bits as u32;
        let mut comp = channel(b, src, (rel / src_bits) as u8)?;
        if src_bits > common {
            let unpacked = unpack_bits(b, comp, common, pass)?;
            comp = channel(b, unpacked, ((rel % src_bits) / common) as u8)?;
        }
        *c = comp;
    }
    if dest_bits > common {
        let per = (dest_bits / common) as usize;
        let mut comps = [DefId::NONE; 16];
        for (i, c) in comps.iter_mut().enumerate().take(n as usize) {
            let unpacked = vec(b, &pieces[i * per..(i + 1) * per])?;
            *c = pack_bits(b, unpacked, dest_bits, pass)?;
        }
        Ok(vec(b, &comps[..n as usize])?)
    } else {
        Ok(vec(b, &pieces[..n as usize])?)
    }
}

/// `nir_iadd_imm` (nir_builder.h:1055-1065): `x` itself for 0.
pub fn iadd_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let y = if bits >= 64 { y } else { y & ((1u64 << bits) - 1) };
    if y == 0 {
        return Ok(x);
    }
    let c = b.imm(bits, y)?;
    b.alu(NirOp::Iadd, &[x.into(), c.into()])
}

/// `nir_iand_imm` (nir_builder.h:1213-1225).
pub fn iand_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let mask = if bits >= 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let y = y & mask;
    if y == 0 {
        return b.imm(bits, 0);
    }
    if y == mask {
        return Ok(x);
    }
    let c = b.imm(bits, y)?;
    b.alu(NirOp::Iand, &[x.into(), c.into()])
}

/// `nir_ine_imm` and so `nir_i2b`: `ine(x, 0)` for `y` 0.
pub fn ine_imm(b: &mut Builder, x: DefId, y: u64) -> Result<DefId, MaliError> {
    let bits = b.sh.def(x).bits;
    let c = b.imm(bits, y)?;
    b.alu(NirOp::Ine, &[x.into(), c.into()])
}

/// `nir_shader_instructions_pass` (`nir_function_instructions_pass`,
/// nir_builder.h:100-116, for each impl :128-152): every
/// instruction, blocks in program order (`nir_foreach_block_safe`), the
/// next instruction saved before the callback (`nir_foreach_instr_safe`);
/// on progress only `preserved` metadata stays (`nir_progress`).
pub fn instructions_pass<E>(
    sh: &mut Shader,
    preserved: u32,
    f: &mut dyn FnMut(&mut Shader, InstrId) -> Result<bool, E>,
) -> Result<bool, E> {
    let mut progress = false;
    let mut b = sh.start_block();
    while !b.is_none() {
        let next_block = sh.block_cf_tree_next(b);
        let mut i = sh.block_first_instr(b);
        while !i.is_none() {
            let next = sh.instr_next(i);
            progress |= f(sh, i)?;
            i = next;
        }
        b = next_block;
    }
    if progress {
        sh.metadata_preserve(preserved);
    }
    Ok(progress)
}

/// `nir_shader_intrinsics_pass` (nir_builder.h:154-172): as
/// [`instructions_pass`], on the intrinsics only.
pub fn intrinsics_pass<E>(
    sh: &mut Shader,
    preserved: u32,
    f: &mut dyn FnMut(&mut Shader, InstrId) -> Result<bool, E>,
) -> Result<bool, E> {
    instructions_pass(sh, preserved, &mut |sh, i| match sh.instr(i).kind {
        Kind::Intrinsic { .. } => f(sh, i),
        _ => Ok(false),
    })
}

/// `nir_scalar_chase_movs` (nir.c:3151-3168) from component `c` of `d`
/// (`nir_scalar_resolved`, nir.h): through `mov`s and vectors to the
/// component that makes it.
pub fn scalar_chase_movs(sh: &Shader, d: DefId, c: u8) -> (DefId, u8) {
    let (mut d, mut c) = (d, c);
    loop {
        let i = sh.def_instr(d);
        let Kind::Alu { op, .. } = sh.instr(i).kind else { break };
        if op == NirOp::Mov {
            let s = sh.instr_src(i, 0);
            c = sh.src(s).swizzle[c as usize];
            d = sh.src_def(s);
        } else if op_is_vec(op) {
            let s = sh.instr_src(i, c as u32);
            c = sh.src(s).swizzle[0];
            d = sh.src_def(s);
        } else {
            break;
        }
    }
    (d, c)
}

/// The constant value of a component, when its def is a load_const
/// (`nir_scalar_is_const` and `nir_scalar_as_uint`).
pub fn scalar_as_const(sh: &Shader, d: DefId, c: u8) -> Option<u64> {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } => Some(sh.const_values(i)[c as usize]),
        _ => None,
    }
}

/// The constant value of a scalar source, when its def is a load_const
/// (`nir_src_is_const` and `nir_src_as_uint`).
pub fn src_as_const(sh: &Shader, s: SrcId) -> Option<u64> {
    let d = sh.src_def(s);
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::LoadConst { .. } if sh.def(d).comps == 1 => Some(sh.const_values(i)[0]),
        _ => None,
    }
}

/// `nir_load_var` (nir_builder.h): a deref of `var` and a `load_deref` of
/// all its components, access none.
pub fn load_var(b: &mut Builder, var: VarId) -> Result<DefId, MaliError> {
    let ty = b.sh.var(var).ty;
    let bits = ty_bits(ty);
    let deref = b.deref_var(var)?;
    b.intrinsic(NirIntrinsic::LoadDeref, ty.components() as u8, bits, &[deref], &[Ix::Set(NirIndex::Access, 0)])
}

/// `nir_store_var` (nir_builder.h:2084-2088, `nir_store_deref_with_access`
/// :1990-1997): a deref of `var` and a `store_deref` with the mask cut to
/// the value's components, access none. A mask the cut leaves empty
/// becomes all the components, as the generated `_nir_build_store_deref`
/// sets it (nir_builder_opcodes_h.py:139-141).
pub fn store_var(b: &mut Builder, var: VarId, value: DefId, writemask: u32) -> Result<(), MaliError> {
    let comps = b.sh.def(value).comps;
    let all = (1u32 << comps) - 1;
    let mask = match writemask & all {
        0 => all,
        m => m,
    };
    let deref = b.deref_var(var)?;
    b.intrinsic(
        NirIntrinsic::StoreDeref,
        comps,
        0,
        &[deref, value],
        &[Ix::Set(NirIndex::WriteMask, mask as i32), Ix::Set(NirIndex::Access, 0)],
    )?;
    Ok(())
}

/// The bit size of a scalar or vector type's components.
pub fn ty_bits(ty: Type) -> u8 {
    match ty.base {
        BaseType::Float16 | BaseType::Int16 | BaseType::Uint16 => 16,
        BaseType::Bool => 1,
        _ => 32,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::super::{AluSrc, Builder, DefId, Kind, NirIntrinsic, NirOp, Shader, Stage};
    use super::{channel, ine_imm, mov_alu, scalar_as_const, scalar_chase_movs};
    use crate::shaderc::online::arena::Arena;

    /// The values of a def made by a `load_const`, None for any other def.
    fn konst(sh: &Shader, d: DefId) -> Option<Vec<u64>> {
        let i = sh.def_instr(d);
        matches!(sh.instr(i).kind, Kind::LoadConst { .. }).then(|| sh.const_values(i).to_vec())
    }

    fn op_of(sh: &Shader, d: DefId) -> Option<NirOp> {
        match sh.instr(sh.def_instr(d)).kind {
            Kind::Alu { op, .. } => Some(op),
            _ => None,
        }
    }

    const ONE: u64 = 0x3f80_0000;
    const TWO: u64 = 0x4000_0000;
    const THREE: u64 = 0x4040_0000;
    const FOUR: u64 = 0x4080_0000;

    /// `constant_fold_alu` (nir_builder.c:125-131, nir_builder.h:749-758):
    /// off, an `fadd` of constants is built; on, it is the constant it
    /// computes, a swizzled constant is a constant, and an operation of a
    /// `bcsel` of two constants is a `bcsel` of the two folds
    /// (`nir_try_constant_fold_alu`).
    #[test]
    fn the_builder_folds_only_with_constant_fold_alu() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let one = b.imm(32, ONE).unwrap();
        let two = b.imm(32, TWO).unwrap();
        let sum = b.alu(NirOp::Fadd, &[one.into(), two.into()]).unwrap();
        assert_eq!(op_of(b.sh, sum), Some(NirOp::Fadd));

        b.constant_fold_alu = true;
        let sum = b.alu(NirOp::Fadd, &[one.into(), two.into()]).unwrap();
        assert_eq!(konst(b.sh, sum), Some(vec![THREE]));

        let pair = b.load_const(32, &[ONE, TWO]).unwrap();
        let swapped = mov_alu(&mut b, AluSrc::swz(pair, &[1, 0]), 2).unwrap();
        assert_eq!(konst(b.sh, swapped), Some(vec![TWO, ONE]));

        let cov = b.intrinsic(NirIntrinsic::LoadCumulativeCoveragePan, 1, 32, &[], &[]).unwrap();
        let c = ine_imm(&mut b, cov, 0).unwrap();
        assert_eq!(op_of(b.sh, c), Some(NirOp::Ine));
        let sel = b.alu(NirOp::Bcsel, &[c.into(), one.into(), two.into()]).unwrap();
        let product = b.alu(NirOp::Fmul, &[sel.into(), two.into()]).unwrap();
        assert_eq!(op_of(b.sh, product), Some(NirOp::Bcsel));
        let pi = b.sh.def_instr(product);
        let src = |n| b.sh.src_def(b.sh.instr_src(pi, n));
        assert_eq!(src(0), c);
        assert_eq!(konst(b.sh, src(1)), Some(vec![TWO]));
        assert_eq!(konst(b.sh, src(2)), Some(vec![FOUR]));
    }

    /// `nir_scalar_chase_movs` goes through a `vec2` and a swizzled `mov`
    /// to the lane that makes the component, and stops at anything else.
    #[test]
    fn a_scalar_is_chased_through_movs_and_vectors() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let a = b.load_const(32, &[7, 0]).unwrap();
        let x = b.imm(32, 3).unwrap();
        let sum = b.alu(NirOp::Iadd, &[x.into(), x.into()]).unwrap();
        let ay = channel(&mut b, a, 1).unwrap();
        let v = super::vec(&mut b, &[ay, sum]).unwrap();
        assert_eq!(scalar_chase_movs(&sh, v, 0), (a, 1));
        assert_eq!(scalar_chase_movs(&sh, v, 1), (sum, 0));
        assert_eq!(scalar_as_const(&sh, a, 1), Some(0));
        assert_eq!(scalar_as_const(&sh, sum, 0), None);
    }
}
