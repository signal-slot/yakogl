// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2018 Intel Corporation
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_flrp.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_builder.c (nir_ssa_for_alu_src)
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_lower_flrp.c,
//    nir_lower_vars_to_ssa.c, nir_phi_builder.c, nir_deref.c, nir_opt_move.c,
//    nir_remove_dead_variables.c, nir.c)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_lower_alu_width.c, nir_builder.c)
// Upstream-Copyright: Copyright (C) 2021 Google (nir_builder.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_flrp`: each `flrp(x, y, t)` becomes `ffma_weak`, `fmul`,
//! `fadd` and `fneg` forms, the form chosen per instruction from its
//! sources and the other `flrp`s that share `t` (`convert_flrp_instruction`,
//! :325-555).
//!
//! On panfrost the pass runs at the end of `gl_nir_opts`
//! (gl_nir_linker.c:117-125) and in `bifrost_postprocess_nir`
//! (bifrost_nir.c:1083), both with the mask 16 | 32 | 64 and
//! `always_precise` false; the first sets `flrp_lowered`, so the second
//! does nothing (:592). The GPU has `ffma` and does not prefer split
//! multiply-adds (bifrost_compile.h:128-133, `nir_prefers_fmad`), so the
//! `have_ffma` branches are the ones taken.
//!
//! Mesa's builder here folds constants (`b.constant_fold_alu`, :560): an
//! operation whose sources are all constants (or `bcsel`s of two
//! constants) becomes the constant it computes, and a constant source
//! read through a swizzle becomes a swizzled constant (`nir_mov_alu`,
//! nir_builder.h:749-758). The port's builder does the same
//! ([`Builder::constant_fold_alu`]); a folded `flrp` result is a constant
//! the next `flrp`s choose their forms from, as in Mesa. The operations
//! built are 16- and 32-bit `fneg`, `fadd`, `fmul` and `ffma_weak`, none
//! of `fold::REFUSED`. A 64-bit `flrp` is refused (ES 2 has no 64-bit
//! float). A 16-bit one reads its constants as Mesa does ([`as_double`]).

use super::super::MaliError;
use super::nir_builder::mov_alu;
use super::{metadata, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirOp, Parent, PassError, Shader};

const PASS: &str = "nir_lower_flrp";

type R<T> = Result<T, PassError>;

/// The forms of :45-197.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Form {
    /// `ffma(b, c, ffma(-a, c, a))`
    StrictFfma,
    /// `ffma(a, (1 - c), bc)`
    SingleFfma,
    /// `a(1 - c) + bc`
    Strict,
    /// `a + c(b - a)`
    Fast,
    /// `bc + (a - c)` for a = 1, `bc + (a + c)` for a = -1.
    ExpandedFfmaAndAdd { subtract_c: bool },
}

/// The values of a source whose def is a `load_const`
/// (`nir_src_as_const_value`).
fn const_value<'s>(sh: &'s Shader, alu: InstrId, n: u32) -> Option<&'s [u64]> {
    let d = sh.src_def(sh.instr_src(alu, n));
    let i = sh.def_instr(d);
    matches!(sh.instr(i).kind, Kind::LoadConst { .. }).then(|| sh.const_values(i))
}

fn f32_of(v: u64) -> f32 {
    f32::from_bits(v as u32)
}

/// A constant as `all_same_constant` reads it: `.f32` for 32 bits, `.f64`
/// for any other size. For 16 bits that reads the value's bits as a
/// double (the union's other bytes are zero): a denormal, never 1.0, as
/// in Mesa.
fn as_double(bits: u8, v: u64) -> f64 {
    if bits == 32 {
        f32_of(v) as f64
    } else {
        f64::from_bits(v)
    }
}

/// `all_same_constant` (:209-240).
fn all_same_constant(sh: &Shader, alu: InstrId, n: u32) -> Option<f64> {
    let val = const_value(sh, alu, n)?;
    let bits = sh.def(sh.instr(alu).def).bits;
    let swizzle = sh.src(sh.instr_src(alu, n)).swizzle;
    let first = as_double(bits, val[swizzle[0] as usize]);
    for &s in swizzle.iter().take(sh.def(sh.instr(alu).def).comps as usize).skip(1) {
        if as_double(bits, val[s as usize]) != first {
            return None;
        }
    }
    Some(first)
}

/// glibc's `frexp` exponent: 0 for zero, infinity and NaN.
fn frexp_exp(x: f64) -> i32 {
    let bits = x.to_bits();
    let e = ((bits >> 52) & 0x7ff) as i32;
    let m = bits & 0xf_ffff_ffff_ffff;
    match e {
        0x7ff => 0,
        0 if m == 0 => 0,
        /* A subnormal: the exponent of its leading bit. */
        0 => -1022 - (m.leading_zeros() as i32 - 12),
        _ => e - 1022,
    }
}

/// glibc's `frexpf` exponent: 0 for zero, infinity and NaN.
fn frexpf_exp(x: f32) -> i32 {
    let bits = x.to_bits();
    let e = ((bits >> 23) & 0xff) as i32;
    let m = bits & 0x7f_ffff;
    match e {
        0xff => 0,
        0 if m == 0 => 0,
        /* A subnormal: the exponent of its leading bit. */
        0 => -126 - (m.leading_zeros() as i32 - 9),
        _ => e - 126,
    }
}

/// `sources_are_constants_with_similar_magnitudes` (:242-293): `frexpf`
/// of `.f32` for 32 bits, `frexp` of `.f64` for any other size (for 16
/// bits the value's bits read as a double, as [`as_double`]).
fn sources_are_constants_with_similar_magnitudes(sh: &Shader, alu: InstrId) -> bool {
    let (Some(val0), Some(val1)) = (const_value(sh, alu, 0), const_value(sh, alu, 1)) else {
        return false;
    };
    let bits = sh.def(sh.instr(alu).def).bits;
    let swizzle0 = sh.src(sh.instr_src(alu, 0)).swizzle;
    let swizzle1 = sh.src(sh.instr_src(alu, 1)).swizzle;
    for i in 0..sh.def(sh.instr(alu).def).comps as usize {
        let (v0, v1) = (val0[swizzle0[i] as usize], val1[swizzle1[i] as usize]);
        let (exp0, exp1, limit) = if bits == 32 {
            (frexpf_exp(f32_of(v0)), frexpf_exp(f32_of(v1)), 23 / 2)
        } else {
            (frexp_exp(f64::from_bits(v0)), frexp_exp(f64::from_bits(v1)), 52 / 2)
        };
        if (exp0 - exp1).abs() > limit {
            return false;
        }
    }
    true
}

/// `nir_alu_srcs_equal` (nir_instr_set.c:571-580).
fn alu_srcs_equal(sh: &Shader, alu1: InstrId, alu2: InstrId, src1: u32, src2: u32) -> bool {
    let s1 = sh.src(sh.instr_src(alu1, src1));
    let s2 = sh.src(sh.instr_src(alu2, src2));
    let n = sh.ssa_alu_instr_src_components(alu1, src1) as usize;
    s1.swizzle[..n] == s2.swizzle[..n] && sh.src_def(sh.instr_src(alu1, src1)) == sh.src_def(sh.instr_src(alu2, src2))
}

/// `similar_flrp_stats` (:295-307).
#[derive(Default)]
struct SimilarFlrpStats {
    src2: u32,
    src0_and_src2: u32,
    src1_and_src2: u32,
}

/// `get_similar_flrp_stats` (:315-352): the other `flrp`s that read the
/// same source 2, in the use list's order.
fn get_similar_flrp_stats(sh: &Shader, alu: InstrId) -> SimilarFlrpStats {
    let mut st = SimilarFlrpStats::default();
    for other_use in sh.foreach_use(sh.src_def(sh.instr_src(alu, 2))) {
        let Parent::Instr(other) = sh.src_parent(other_use) else { continue };
        if other == alu {
            continue;
        }
        if !matches!(sh.instr(other).kind, Kind::Alu { op: NirOp::Flrp, .. }) {
            continue;
        }
        if !alu_srcs_equal(sh, alu, other, 2, 2) {
            continue;
        }
        if alu_srcs_equal(sh, alu, other, 0, 0) {
            st.src0_and_src2 += 1;
        } else if alu_srcs_equal(sh, alu, other, 1, 1) {
            st.src1_and_src2 += 1;
        } else {
            st.src2 += 1;
        }
    }
    st
}

/// The choice of `convert_flrp_instruction` (:325-555) with `have_ffma`
/// and `always_precise` false.
fn choose(sh: &Shader, alu: InstrId) -> Form {
    let Kind::Alu { fp_math_ctrl, .. } = sh.instr(alu).kind else { unreachable!("a flrp") };
    /* nir_alu_instr_is_exact */
    if fp_math_ctrl & super::fp::EXACT != 0 {
        return Form::StrictFfma;
    }
    if sources_are_constants_with_similar_magnitudes(sh, alu) {
        return Form::Fast;
    }
    if let Some(x) = all_same_constant(sh, alu, 0) {
        if x == 1.0 {
            return Form::ExpandedFfmaAndAdd { subtract_c: true };
        } else if x == -1.0 {
            return Form::ExpandedFfmaAndAdd { subtract_c: false };
        }
    }
    if matches!(all_same_constant(sh, alu, 1), Some(y) if y == -1.0 || y == 1.0) {
        return Form::Strict;
    }
    let st = get_similar_flrp_stats(sh, alu);
    if st.src0_and_src2 > 0 {
        return Form::StrictFfma;
    }
    if st.src1_and_src2 > 0 {
        return Form::SingleFfma;
    }
    if const_value(sh, alu, 2).is_some() {
        return Form::Strict;
    }
    Form::Fast
}

/// `nir_ssa_for_alu_src` (nir_builder.c:461-470): the source's def when
/// its swizzle is trivial (`nir_alu_has_trivial_src`), else `nir_mov_alu`
/// of it (with the builder's `constant_fold_alu`, a constant's swizzled
/// values).
fn ssa_for_alu_src(b: &mut Builder, alu: InstrId, n: u32) -> R<DefId> {
    let s = *b.sh.src(b.sh.instr_src(alu, n));
    let d = b.sh.src_def(b.sh.instr_src(alu, n));
    let comps = b.sh.ssa_alu_instr_src_components(alu, n) as usize;
    let trivial = b.sh.def(d).comps as usize == comps && (0..comps).all(|k| s.swizzle[k] as usize == k);
    if trivial {
        return Ok(d);
    }
    Ok(mov_alu(b, AluSrc { def: d, swizzle: s.swizzle }, comps as u8)?)
}

/// The replacements of :45-197; the `flrp` stays until the end (its
/// sources decide the forms of the `flrp`s after it).
fn replace(sh: &mut Shader, alu: InstrId, form: Form) -> R<()> {
    let Kind::Alu { fp_math_ctrl, .. } = sh.instr(alu).kind else { unreachable!("a flrp") };
    let bits = sh.def(sh.instr(alu).def).bits;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    /* lower_flrp_impl (:559-560) */
    b.constant_fold_alu = true;
    b.fp_math_ctrl = fp_math_ctrl;
    let a = ssa_for_alu_src(&mut b, alu, 0)?;
    let y = ssa_for_alu_src(&mut b, alu, 1)?;
    let c = ssa_for_alu_src(&mut b, alu, 2)?;
    /* nir_imm_floatN_t(1.0, bit_size) */
    let one_bits = if bits == 16 { 0x3c00 } else { (1.0f32).to_bits() as u64 };
    let one = |b: &mut Builder| b.load_const(bits, &[one_bits]);
    let result = match form {
        Form::StrictFfma => {
            let neg_a = b.alu(NirOp::Fneg, &[a.into()])?;
            let inner = b.alu(NirOp::FfmaWeak, &[neg_a.into(), c.into(), a.into()])?;
            b.alu(NirOp::FfmaWeak, &[y.into(), c.into(), inner.into()])?
        }
        Form::SingleFfma => {
            let neg_c = b.alu(NirOp::Fneg, &[c.into()])?;
            let k = one(&mut b)?;
            let one_minus_c = b.alu(NirOp::Fadd, &[k.into(), neg_c.into()])?;
            let b_times_c = b.alu(NirOp::Fmul, &[y.into(), c.into()])?;
            b.alu(NirOp::FfmaWeak, &[a.into(), one_minus_c.into(), b_times_c.into()])?
        }
        Form::Strict => {
            let neg_c = b.alu(NirOp::Fneg, &[c.into()])?;
            let k = one(&mut b)?;
            let one_minus_c = b.alu(NirOp::Fadd, &[k.into(), neg_c.into()])?;
            let first = b.alu(NirOp::Fmul, &[a.into(), one_minus_c.into()])?;
            let second = b.alu(NirOp::Fmul, &[y.into(), c.into()])?;
            b.alu(NirOp::Fadd, &[first.into(), second.into()])?
        }
        Form::Fast => {
            let neg_a = b.alu(NirOp::Fneg, &[a.into()])?;
            let b_minus_a = b.alu(NirOp::Fadd, &[y.into(), neg_a.into()])?;
            let product = b.alu(NirOp::Fmul, &[c.into(), b_minus_a.into()])?;
            b.alu(NirOp::Fadd, &[a.into(), product.into()])?
        }
        Form::ExpandedFfmaAndAdd { subtract_c } => {
            let b_times_c = b.alu(NirOp::Fmul, &[y.into(), c.into()])?;
            let inner = if subtract_c {
                let neg_c = b.alu(NirOp::Fneg, &[c.into()])?;
                b.alu(NirOp::Fadd, &[a.into(), neg_c.into()])?
            } else {
                b.alu(NirOp::Fadd, &[a.into(), c.into()])?
            };
            b.alu(NirOp::Fadd, &[inner.into(), b_times_c.into()])?
        }
    };
    let old = sh.instr(alu).def;
    sh.def_rewrite_uses(old, result);
    Ok(())
}

/// Whether `i` is a `flrp` of a bit size in `mask`; a size this port does
/// not lower is refused.
fn is_lowered_flrp(sh: &Shader, i: InstrId, mask: u32) -> R<bool> {
    if !matches!(sh.instr(i).kind, Kind::Alu { op: NirOp::Flrp, .. }) {
        return Ok(false);
    }
    let bits = sh.def(sh.instr(i).def).bits as u32;
    if bits & mask == 0 {
        return Ok(false);
    }
    if bits == 64 {
        return Err(PassError::Refused { pass: PASS, shape: "a flrp of 64 bits" });
    }
    Ok(true)
}

/// `nir_lower_flrp` (:589-618) with `always_precise` false: true when a
/// `flrp` was lowered. `lowering_mask` is the bit sizes to lower.
pub fn lower_flrp(sh: &mut Shader, lowering_mask: u32) -> R<bool> {
    if sh.flrp_lowered || lowering_mask == 0 {
        return Ok(false);
    }
    /* The refusal (a 64-bit flrp) before the first change. */
    let mut n = 0;
    let mut block = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            n += 1;
            is_lowered_flrp(sh, i, lowering_mask)?;
        }
        block = sh.block_cf_tree_next(block);
    }

    /* lower_flrp_impl (:557-581): nir_foreach_block, then
     * nir_foreach_instr_safe. The dead list is the lowered flrps in order
     * (at most one per instruction, so the count above bounds it). */
    let dead = sh.arena.alloc_filled(n, InstrId::NONE).map_err(|_| MaliError::OutOfScratch)?;
    let mut num_dead = 0;
    let mut block = sh.start_block();
    while !block.is_none() {
        let mut i = sh.block_first_instr(block);
        while !i.is_none() {
            let next = sh.instr_next(i);
            if is_lowered_flrp(sh, i, lowering_mask)? {
                let form = choose(sh, i);
                replace(sh, i, form)?;
                dead[num_dead] = i;
                num_dead += 1;
            }
            i = next;
        }
        block = sh.block_cf_tree_next(block);
    }
    sh.progress(true, metadata::CONTROL_FLOW);

    let progress = num_dead != 0;
    for &i in &dead[..num_dead] {
        sh.instr_remove(i);
    }
    sh.flrp_lowered = true;
    Ok(progress)
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;

    use super::super::parse::printed;
    use super::super::tests::{load, store, var};
    use super::super::{mode, AluSrc, Builder, DefId, NirOp, Shader, Stage};
    use super::lower_flrp;
    use crate::shaderc::online::arena::Arena;

    const MASK: u32 = 16 | 32 | 64;

    /// `gl_Position = mix(a, b, t); v = mix(a, c, t); w = mix(vec4(1.0),
    /// c, s);` (a, b, c vec4 attributes, t, s float uniforms) as Mesa
    /// 26.2.1 has it before `nir_lower_flrp` in `gl_nir_opts` (drawn with
    /// `NIR_DEBUG=print_vs` on the drm-shim).
    fn three_mixes(sh: &mut Shader) {
        let a = var(sh, mode::SHADER_IN, 4, 1, "a");
        let bv = var(sh, mode::SHADER_IN, 4, 1, "b");
        let c = var(sh, mode::SHADER_IN, 4, 1, "c");
        let pos = var(sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let v = var(sh, mode::SHADER_OUT, 4, 1, "v");
        let w = var(sh, mode::SHADER_OUT, 4, 1, "w");
        let t = var(sh, mode::UNIFORM, 1, 1, "t");
        let s = var(sh, mode::UNIFORM, 1, 1, "s");
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let x4 = |d: DefId| AluSrc::swz(d, &[0, 0, 0, 0]);
        let one = (1.0f32).to_bits() as u64;
        let k = b.load_const(32, &[one; 4]).unwrap();
        let o = b.deref_var(pos).unwrap();
        let ad = b.deref_var(a).unwrap();
        let al = load(&mut b, ad, 4);
        let bd = b.deref_var(bv).unwrap();
        let bl = load(&mut b, bd, 4);
        let td = b.deref_var(t).unwrap();
        let tl = load(&mut b, td, 1);
        let f = b.alu(NirOp::Flrp, &[al.into(), bl.into(), x4(tl)]).unwrap();
        store(&mut b, o, f, 4, 0xf);
        let o = b.deref_var(v).unwrap();
        let cd = b.deref_var(c).unwrap();
        let cl = load(&mut b, cd, 4);
        let f = b.alu(NirOp::Flrp, &[al.into(), cl.into(), x4(tl)]).unwrap();
        store(&mut b, o, f, 4, 0xf);
        let o = b.deref_var(w).unwrap();
        let sd = b.deref_var(s).unwrap();
        let sl = load(&mut b, sd, 1);
        let f = b.alu(NirOp::Flrp, &[k.into(), cl.into(), x4(sl)]).unwrap();
        store(&mut b, o, f, 4, 0xf);
    }

    /// A 16-bit flrp of no constant takes the fast form `x + t(y - x)`
    /// (gm2_fsmisc_7, fragment: Mesa's prints around `gl_nir_opts`'s
    /// `nir_lower_flrp` at the link).
    #[test]
    fn a_16_bit_flrp_lowers_as_mesa_lowers_it() {
        super::super::parse::check(
            Stage::Fragment,
            r"decl_var shader_in INTERP_MODE_NONE none mediump vec4 a (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump vec4 b (VARYING_SLOT_VAR1.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none mediump float t (VARYING_SLOT_VAR2.x, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &a (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16x4   %3 = f2fmp %2
    32     %4 = deref_var &b (shader_in mediump vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    16x4   %6 = f2fmp %5
    32     %7 = deref_var &t (shader_in mediump float)
    32     %8 = @load_deref (%7) (access=none)
    16     %9 = f2fmp %8
    16x4  %10 = flrp %3, %6, %9.xxxx
    32x4  %11 = f2f32 %10
                @store_deref (%0, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
            Some(
                r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_FragColor (shader_out mediump vec4)
    32     %1 = deref_var &a (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16x4   %3 = f2fmp %2
    32     %4 = deref_var &b (shader_in mediump vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    16x4   %6 = f2fmp %5
    32     %7 = deref_var &t (shader_in mediump float)
    32     %8 = @load_deref (%7) (access=none)
    16     %9 = f2fmp %8
    16x4  %10 = mov %9.xxxx
    16x4  %11 = fneg %3
    16x4  %12 = fadd %6, %11
    16x4  %13 = fmul %10, %12
    16x4  %14 = fadd %3, %13
    32x4  %15 = f2f32 %14
                @store_deref (%0, %15) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
            ),
            &mut |sh| lower_flrp(sh, MASK),
        );
    }

    /// A 16-bit constant read as Mesa reads it for a size other than 32
    /// (`.f64` of the value's bits): 1.0 (0x3c00) is a denormal, not 1.0;
    /// glibc's `frexp` of it.
    #[test]
    fn a_16_bit_constant_reads_as_a_denormal_double() {
        use super::{as_double, frexp_exp};
        assert_ne!(as_double(16, 0x3c00), 1.0);
        assert_eq!(as_double(32, (1.0f32).to_bits() as u64), 1.0);
        assert_eq!(frexp_exp(f64::from_bits(0x3c00)), -1060);
        assert_eq!(frexp_exp(1.0), 1);
        assert_eq!(frexp_exp(0.0), 0);
    }

    /// Two flrps that share x and t take two `ffma_weak`s each
    /// (`replace_with_strict_ffma`); x = 1.0 takes `bt + (1 - t)`
    /// (`replace_with_expanded_ffma_and_add`). Mesa's dump after the pass.
    #[test]
    fn shared_and_constant_flrps_lower_as_mesa_lowers_them() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        three_mixes(&mut sh);
        let before = printed(&mut sh);
        assert!(before.contains("    32x4  %16 = flrp %0 (1.000000, 1.000000, 1.000000, 1.000000), %11, %15.xxxx\n"));
        assert_eq!(lower_flrp(&mut sh, MASK), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32x4   %0 = load_const (0x3f800000, 0x3f800000, 0x3f800000, 0x3f800000) = (1.000000, 1.000000, 1.000000, 1.000000)
    32     %1 = deref_var &gl_Position (shader_out highp vec4)
    32     %2 = deref_var &a (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = deref_var &b (shader_in highp vec4)
    32x4   %5 = @load_deref (%4) (access=none)
    32     %6 = deref_var &t (uniform highp float)
    32     %7 = @load_deref (%6) (access=none)
    32x4   %8 = mov %7.xxxx
    32x4   %9 = fneg %3
    32x4  %10 = ffma_weak %9, %8, %3
    32x4  %11 = ffma_weak %5, %8, %10
                @store_deref (%1, %11) (wrmask=xyzw, access=none)
    32    %12 = deref_var &v (shader_out highp vec4)
    32    %13 = deref_var &c (shader_in highp vec4)
    32x4  %14 = @load_deref (%13) (access=none)
    32x4  %15 = mov %7.xxxx
    32x4  %16 = fneg %3
    32x4  %17 = ffma_weak %16, %15, %3
    32x4  %18 = ffma_weak %14, %15, %17
                @store_deref (%12, %18) (wrmask=xyzw, access=none)
    32    %19 = deref_var &w (shader_out highp vec4)
    32    %20 = deref_var &s (uniform highp float)
    32    %21 = @load_deref (%20) (access=none)
    32x4  %22 = mov %21.xxxx
    32x4  %23 = fmul %14, %22
    32x4  %24 = fneg %22
    32x4  %25 = fadd %0 (1.000000, 1.000000, 1.000000, 1.000000), %24
    32x4  %26 = fadd %25, %23
                @store_deref (%19, %26) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
        /* flrp_lowered: a second call does nothing (:592). */
        assert_eq!(lower_flrp(&mut sh, MASK), Ok(false));
    }

    /// `gl_Position = mix(a, b, t);` alone: `a + t(b - a)`
    /// (`replace_with_fast`). Mesa's dump after the pass.
    #[test]
    fn a_lone_flrp_takes_the_fast_form() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let a = var(&mut sh, mode::SHADER_IN, 4, 1, "a");
        let bv = var(&mut sh, mode::SHADER_IN, 4, 1, "b");
        let pos = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let t = var(&mut sh, mode::UNIFORM, 1, 1, "t");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let o = b.deref_var(pos).unwrap();
        let ad = b.deref_var(a).unwrap();
        let al = load(&mut b, ad, 4);
        let bd = b.deref_var(bv).unwrap();
        let bl = load(&mut b, bd, 4);
        let td = b.deref_var(t).unwrap();
        let tl = load(&mut b, td, 1);
        let f = b.alu(NirOp::Flrp, &[al.into(), bl.into(), AluSrc::swz(tl, &[0, 0, 0, 0])]).unwrap();
        store(&mut b, o, f, 4, 0xf);
        assert_eq!(lower_flrp(&mut sh, MASK), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32     %0 = deref_var &gl_Position (shader_out highp vec4)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &b (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = deref_var &t (uniform highp float)
    32     %6 = @load_deref (%5) (access=none)
    32x4   %7 = mov %6.xxxx
    32x4   %8 = fneg %2
    32x4   %9 = fadd %4, %8
    32x4  %10 = fmul %7, %9
    32x4  %11 = fadd %2, %10
                @store_deref (%0, %11) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
    }

    /// Constant x and y take the fast form `x + t(y - x)`, and the pass's
    /// builder (`constant_fold_alu`) folds `-x` and `y - x` into
    /// constants; the swizzled t is a `mov` (gm2_fsmisc_6, fragment:
    /// Mesa's prints around `gl_nir_opts`'s `nir_lower_flrp` at the link,
    /// cut to the `flrp`, its sources and its use).
    #[test]
    fn a_flrp_of_constants_folds_as_mesa_folds_it() {
        super::super::parse::check(
            Stage::Fragment,
            r"decl_var shader_in INTERP_MODE_NONE none mediump vec4 dist (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragColor (FRAG_RESULT_COLOR.xyzw, 0, 0)
impl main {
    block b0:  // preds:
    32    %0 = deref_var &dist (shader_in mediump vec4)
    32x4  %1 = @load_deref (%0) (access=none)
    16x4  %2 = f2fmp %1
    16    %3 = fexp2 %2.x
    32    %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4  %5 = load_const (0x0000, 0x3800, 0x3a66, 0x3a66) = (0.000000, 0.500000, 0.799805, 0.799805)
    16x4  %6 = load_const (0x3c00, 0x3c00, 0x3c00, 0x3c00) = (1.000000, 1.000000, 1.000000, 1.000000)
    16x4  %7 = flrp %5 (0.000000, 0.500000, 0.799805, 0.799805), %6 (1.000000, 1.000000, 1.000000, 1.000000), %3.xxxx
    32x4  %8 = f2f32 %7
               @store_deref (%4, %8) (wrmask=xyzw, access=none)
               // succs: b1
    block b1:
}
",
            Some(
                r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &dist (shader_in mediump vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    16x4   %2 = f2fmp %1
    16     %3 = fexp2 %2.x
    32     %4 = deref_var &gl_FragColor (shader_out mediump vec4)
    16x4   %5 = load_const (0x0000, 0x3800, 0x3a66, 0x3a66) = (0.000000, 0.500000, 0.799805, 0.799805)
    16x4   %6 = load_const (0x3c00, 0x3c00, 0x3c00, 0x3c00) = (1.000000, 1.000000, 1.000000, 1.000000) = (15360, 15360, 15360, 15360)
    16x4   %7 = mov %3.xxxx
    16x4   %8 = load_const (0x8000, 0xb800, 0xba66, 0xba66) = (-0.000000, -0.500000, -0.799805, -0.799805) = (-32768, -18432, -17818, -17818) = (32768, 47104, 47718, 47718)
    16x4   %9 = load_const (0x3c00, 0x3800, 0x3268, 0x3268) = (1.000000, 0.500000, 0.200195, 0.200195)
    16x4  %10 = fmul %7, %9 (1.000000, 0.500000, 0.200195, 0.200195)
    16x4  %11 = fadd %5 (0.000000, 0.500000, 0.799805, 0.799805), %10
    32x4  %12 = f2f32 %11
                @store_deref (%4, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
",
            ),
            &mut |sh| lower_flrp(sh, MASK),
        );
    }

    /// No flrp at all is no progress, and `flrp_lowered` is set.
    #[test]
    fn no_flrp_is_no_progress() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let at = sh.after_impl();
        Builder::at(&mut sh, at).imm_f32(0.25).unwrap();
        assert_eq!(lower_flrp(&mut sh, MASK), Ok(false));
        assert!(sh.flrp_lowered);
    }

    /// glibc's frexpf exponents.
    #[test]
    fn frexpf_exponents() {
        use super::frexpf_exp;
        assert_eq!(frexpf_exp(1.0), 1);
        assert_eq!(frexpf_exp(0.5), 0);
        assert_eq!(frexpf_exp(3.0), 2);
        assert_eq!(frexpf_exp(0.0), 0);
        assert_eq!(frexpf_exp(f32::MIN_POSITIVE), -125);
        assert_eq!(frexpf_exp(f32::from_bits(1)), -148);
        assert_eq!(frexpf_exp(f32::INFINITY), 0);
    }
}
