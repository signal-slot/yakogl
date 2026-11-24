// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2014 Intel Corporation
// Derived from Mesa 26.2.1 src/compiler/nir/nir_builder.h and nir.c
// (nir_scalar_chase_movs) (MIT; holders from those files' headers). The upstream part stays under its licence
// (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! nir_builder.h's helpers that the IO steps share (io_vs.rs, io_fs.rs):
//! swizzles and channels, vectors, integer immediates, variable loads and
//! stores, and `nir_shader_intrinsics_pass`. Each is the Mesa function of
//! its name.

use super::*;

/// `nir_mov_alu` (nir_builder.h:737-768) without `constant_fold_alu` (off
/// in the passes' builders): the def itself when the swizzle is the
/// identity over all its components. The `mov` takes `src` as it is
/// (`mov->src[0] = src`), its swizzle past the source's components
/// included, without the clamp of `nir_build_alu`.
pub fn mov_alu(b: &mut Builder, src: AluSrc, num_components: u8) -> Result<DefId, MaliError> {
    if b.sh.def(src.def).comps == num_components && (0..num_components).all(|i| src.swizzle[i as usize] == i) {
        return Ok(src.def);
    }
    let d = b.alu_comps(NirOp::Mov, num_components, &[src])?;
    let s = b.sh.instr_src(b.sh.def_instr(d), 0);
    b.sh.src_mut(s).swizzle = src.swizzle;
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

/// `nir_extract_bits` (nir_builder.h:1533-1600) where every source and the
/// destination have one bit size and the first bit is a whole component:
/// the components taken with `nir_channel` and put together by `nir_vec`.
/// Other forms need the pack and unpack opcodes and are refused, in the
/// name of the calling pass `pass`.
pub fn extract_bits(
    b: &mut Builder,
    srcs: &[DefId],
    first_bit: u32,
    n: u32,
    bits: u32,
    pass: &'static str,
) -> Result<DefId, PassError> {
    let mut common = bits;
    for &s in srcs {
        common = common.min(b.sh.def(s).bits as u32);
    }
    if first_bit > 0 {
        common = common.min(1 << first_bit.trailing_zeros());
    }
    if common != bits || srcs.iter().any(|&s| b.sh.def(s).bits as u32 != bits) {
        return Err(PassError::Refused { pass, shape: "nir_extract_bits across bit sizes" });
    }
    let mut comps = [DefId::NONE; 16];
    let (mut src_idx, mut src_start, mut src_end) = (usize::MAX, 0u32, 0u32);
    for (i, c) in comps.iter_mut().enumerate().take(n as usize) {
        let bit = first_bit + i as u32 * common;
        while bit >= src_end {
            src_idx = src_idx.wrapping_add(1);
            let s = srcs[src_idx];
            src_start = src_end;
            src_end += b.sh.def(s).bits as u32 * b.sh.def(s).comps as u32;
        }
        let rel = bit - src_start;
        *c = channel(b, srcs[src_idx], (rel / bits) as u8)?;
    }
    Ok(vec(b, &comps[..n as usize])?)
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
        BaseType::Float16 => 16,
        BaseType::Bool => 1,
        _ => 32,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::shaderc::online::arena::Arena;

    /// `nir_scalar_chase_movs` goes through a `vec2` and a swizzled `mov`
    /// to the lane that makes the component, and stops at anything else.
    #[test]
    fn a_scalar_is_chased_through_movs_and_vectors() {
        let mut buf = std::vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Fragment).unwrap();
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let a = b.load_const(32, &[7, 0]).unwrap();
        let x = b.imm(32, 3).unwrap();
        let sum = b.alu(NirOp::Iadd, &[x.into(), x.into()]).unwrap();
        let ay = channel(&mut b, a, 1).unwrap();
        let v = vec(&mut b, &[ay, sum]).unwrap();
        assert_eq!(scalar_chase_movs(&sh, v, 0), (a, 1));
        assert_eq!(scalar_chase_movs(&sh, v, 1), (sum, 0));
        assert_eq!(scalar_as_const(&sh, a, 1), Some(0));
        assert_eq!(scalar_as_const(&sh, sum, 0), None);
    }
}
