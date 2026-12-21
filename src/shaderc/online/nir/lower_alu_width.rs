// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2015 Broadcom
// SPDX-FileCopyrightText: 2014 Intel Corporation
// SPDX-FileCopyrightText: 2020, 2026 Collabora Ltd.
// SPDX-FileCopyrightText: 2022 Alyssa Rosenzweig
// SPDX-FileCopyrightText: 2025 Arm Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_alu_width.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir.c (nir_function_impl_lower_instructions)
// Upstream: Mesa 26.2.1 src/panfrost/compiler/bifrost/bifrost_nir.c (bi_vectorize_filter)
// Upstream-Copyright: Copyright (C) 2014-2015 Broadcom (nir_lower_alu_width.c, nir_builder.c)
// Upstream-Copyright: Copyright (C) 2014, 2016, 2018 Intel Corporation (nir_lower_flrp.c,
//    nir_lower_vars_to_ssa.c, nir_phi_builder.c, nir_deref.c, nir_opt_move.c,
//    nir_remove_dead_variables.c, nir.c)
// Upstream-Copyright: Copyright (C) 2020, 2026 Collabora, Ltd., Copyright (C) 2022 Alyssa
//    Rosenzweig and Copyright (C) 2025 Arm Ltd. (bifrost_nir.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_alu_width` with panfrost's `bi_vectorize_filter`: an ALU
//! operation wider than the width the filter gives splits into operations
//! of that width joined by a `vecN`; `fdotN` becomes a chain of `fmul` and
//! `ffma_weak`.
//!
//! Panfrost calls it with `bi_vectorize_filter` in `bi_optimize_loop`
//! (bifrost_nir.c:228), `bi_optimize_late` (:339, :351, :366) and
//! `bifrost_postprocess_nir` (:1088) (docs/notes/mali-shader-nir.md 5.3
//! C21, 5.4, 5.5). The filter is ported for v10 (the Mali-G610 and G310,
//! `pan_arch` 10): 32-bit operations get width 1, 16-bit 2, 8-bit 4,
//! 1-bit none.
//!
//! The walk is `nir_shader_lower_instructions` (nir.c:2316-2380): the
//! replacement goes after the instruction, the old uses move to it in
//! their order, the instruction goes with the sources that die with it
//! ([`Shader::instr_free_and_dce`]), and the walk goes on with the first new
//! instruction. The GPU has `ffma` and does not prefer a split
//! (bifrost_compile.h:128-133), so `fdot` takes `lower_fdot`'s ffma chain,
//! in reverse lane order unless the operation is exact.
//!
//! The pass is per instruction, so any control flow is walked block by
//! block (`nir_foreach_block_safe`).
//!
//! Refused by name, before the shader changes: the operations whose
//! lowering needs the shader's options or a builder
//! this port does not have (`pack_half_2x16`, `unpack_half_2x16`,
//! `pack_uvec2_to_uint`, `pack_uvec4_to_uint`, `fdph`, `pack_64_4x16`,
//! `bfdot*`, the `b32all`/`b32any` reductions). The `ball`/`bany`
//! reductions become a chain of lane compares as `lower_reduction` builds
//! it.

use super::super::MaliError;
use super::{fp, metadata, op_vec, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirOp, PassError, Shader};

const PASS: &str = "nir_lower_alu_width";

/// `bi_vectorize_filter` (bifrost_nir.c:106-179) for `pan_arch` 10: a
/// phi's width by its bit size (:110-118), an ALU instruction's by its
/// operation, 0 for any other instruction.
pub(super) fn bi_vectorize_filter(sh: &Shader, i: InstrId) -> u8 {
    if matches!(sh.instr(i).kind, Kind::Phi) {
        return match sh.def(sh.instr(i).def).bits {
            8 => 4,
            16 => 2,
            _ => 1,
        };
    }
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return 0 };
    let name = op.info().name;
    if (name.starts_with("ball_") || name.starts_with("bany_")) && name.ends_with(['2', '3', '4']) {
        return 1;
    }
    match name {
        "pack_uvec2_to_uint" | "pack_uvec4_to_uint" => return 0,
        "frcp" | "frsq" | "ishl" | "ishr" | "ushr" | "extract_u16" | "extract_i16" | "insert_u16" => return 1,
        /* Packed F16 conversions on v10 and earlier. */
        "f2f16" | "f2f16_rtz" | "f2f16_rtne" | "u2f16" | "i2f16" => return 2,
        _ => {}
    }
    let src0 = sh.src_def(sh.instr_src(i, 0));
    let bit_size = sh.def(sh.instr(i).def).bits.max(sh.def(src0).bits);
    if bit_size == 1 {
        0
    } else {
        (32 / bit_size).max(1)
    }
}

/// `inst_is_vector_alu` (:43-55).
fn inst_is_vector_alu(sh: &Shader, i: InstrId) -> bool {
    let Kind::Alu { op, .. } = sh.instr(i).kind else { return false };
    sh.def(sh.instr(i).def).comps > 1 || op.info().input_sizes[0] > 1
}

/// What the port does with an operation of `lower_alu_instr_width`'s
/// switch (:230-399).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Case {
    /// Left as it is.
    Leave,
    /// The `fdot` chain ([`lower_fdot`]).
    Fdot,
    /// `LOWER_REDUCTION` (:222-228): the lane operation and the merge
    /// ([`lower_reduction`]).
    Reduction(NirOp, NirOp),
    /// The default split ([`lower_split`]).
    Split,
}

/// The case of `op`; refused by name for the cases not ported.
fn switch_case(op: NirOp) -> Result<Case, PassError> {
    let name = op.info().name;
    match name {
        "vec16" | "vec8" | "vec5" | "vec4" | "vec3" | "vec2" | "cube_amd" => Ok(Case::Leave),
        "unpack_unorm_4x8" | "unpack_snorm_4x8" | "unpack_unorm_2x16" | "unpack_snorm_2x16" | "mqsad_4x8"
        | "uadd64_32" | "umad64_32" => Ok(Case::Leave),
        /* lower_pack_64_2x32 and lower_pack_32_2x16 are not set for
         * panfrost (bifrost_compile.h:100-136). */
        "pack_64_2x32" | "pack_32_2x16" => Ok(Case::Leave),
        "unpack_64_2x32" | "unpack_64_4x16" | "unpack_32_2x16" | "unpack_32_4x8" | "unpack_double_2x32_dxil" => {
            Ok(Case::Leave)
        }
        "fdot2" | "fdot3" | "fdot4" | "fdot8" | "fdot16" => Ok(Case::Fdot),
        "pack_half_2x16" | "unpack_half_2x16" | "pack_uvec2_to_uint" | "pack_uvec4_to_uint" | "fdph"
        | "pack_64_4x16" => Err(PassError::Refused { pass: PASS, shape: "a pack, unpack or fdph lowering" }),
        /* :377-380 */
        _ if name.starts_with("ball_fequal") => Ok(Case::Reduction(NirOp::Feq, NirOp::Iand)),
        _ if name.starts_with("ball_iequal") => Ok(Case::Reduction(NirOp::Ieq, NirOp::Iand)),
        _ if name.starts_with("bany_fnequal") => Ok(Case::Reduction(NirOp::Fneu, NirOp::Ior)),
        _ if name.starts_with("bany_inequal") => Ok(Case::Reduction(NirOp::Ine, NirOp::Ior)),
        _ if name.starts_with("bfdot") || name.starts_with("b32all_") || name.starts_with("b32any_") => {
            Err(PassError::Refused { pass: PASS, shape: "a bfdot or b32 boolean reduction" })
        }
        _ => Ok(Case::Split),
    }
}

/// `alu_is_swizzled_in_bounds` (:70-86).
fn alu_is_swizzled_in_bounds(sh: &Shader, alu: InstrId, width: u32) -> bool {
    let Kind::Alu { op, .. } = sh.instr(alu).kind else { return false };
    let info = op.info();
    let comps = sh.def(sh.instr(alu).def).comps as usize;
    for i in 0..info.num_inputs as u32 {
        if info.input_sizes[i as usize] == 1 {
            continue;
        }
        let mask = !(width - 1);
        let swz = sh.src(sh.instr_src(alu, i)).swizzle;
        for j in 1..comps {
            if (swz[0] as u32 & mask) != (swz[j] as u32 & mask) {
                return false;
            }
        }
    }
    true
}

/// Create an ALU instruction with the given sources and swizzles, set its
/// `fp_math_ctrl` as the C sets the field, and insert it at the builder.
fn insert_alu(b: &mut Builder, op: NirOp, srcs: &[AluSrc], comps: u8, bits: u8, ctrl: u8) -> Result<DefId, MaliError> {
    let i = b.sh.alu_create(op, srcs, comps, bits)?;
    if let Kind::Alu { ref mut fp_math_ctrl, .. } = b.sh.instr_mut(i).kind {
        *fp_math_ctrl = ctrl;
    }
    b.insert(i)?;
    Ok(b.sh.instr(i).def)
}

/// The source `n` of `alu` with its swizzle (`nir_alu_src_copy`).
fn alu_src(sh: &Shader, alu: InstrId, n: u32) -> AluSrc {
    let s = sh.instr_src(alu, n);
    AluSrc { def: sh.src_def(s), swizzle: sh.src(s).swizzle }
}

/// `lower_fdot` (:153-197) with `ffma` preferred: a chain over the lanes,
/// reversed unless exact.
fn lower_fdot(b: &mut Builder, alu: InstrId, op: NirOp, ctrl: u8) -> Result<DefId, MaliError> {
    let reverse_order = ctrl & fp::EXACT == 0;
    let n = op.info().input_sizes[0] as usize;
    let bits = b.sh.def(b.sh.instr(alu).def).bits;
    let mut prev = DefId::NONE;
    for i in 0..n {
        let channel = if reverse_order { n - 1 - i } else { i };
        let mut s = [alu_src(b.sh, alu, 0), alu_src(b.sh, alu, 1), AluSrc::from(prev)];
        for src in s.iter_mut().take(2) {
            src.swizzle[0] = src.swizzle[channel];
        }
        prev = if prev.is_none() {
            insert_alu(b, NirOp::Fmul, &s[..2], 1, bits, ctrl)?
        } else {
            insert_alu(b, NirOp::FfmaWeak, &s, 1, bits, ctrl)?
        };
    }
    Ok(prev)
}

/// `lower_reduction` (:95-126) with `reverse_order` (`LOWER_REDUCTION`):
/// `chan_op` on each lane from the last down, each result after the first
/// merged into the last with `merge_op` (`nir_build_alu`).
fn lower_reduction(
    b: &mut Builder,
    alu: InstrId,
    op: NirOp,
    chan_op: NirOp,
    merge_op: NirOp,
    ctrl: u8,
) -> Result<DefId, MaliError> {
    let n = op.info().input_sizes[0] as usize;
    let num_inputs = chan_op.info().num_inputs as usize;
    let bits = b.sh.def(b.sh.instr(alu).def).bits;
    let mut last = DefId::NONE;
    for i in 0..n {
        let channel = n - 1 - i;
        let mut s = [alu_src(b.sh, alu, 0), alu_src(b.sh, alu, 1)];
        for src in s.iter_mut().take(num_inputs) {
            src.swizzle[0] = src.swizzle[channel];
        }
        /* chan->fp_math_ctrl = alu->fp_math_ctrl, unmasked */
        let chan = insert_alu(b, chan_op, &s[..num_inputs], 1, bits, ctrl)?;
        last = if i == 0 { chan } else { b.alu(merge_op, &[last.into(), chan.into()])? };
    }
    Ok(last)
}

/// Whether the default split of `lower_alu_instr_width` (:403-416) splits
/// `alu` at `width`.
fn split_happens(sh: &Shader, alu: InstrId, width: u8) -> bool {
    let n = sh.def(sh.instr(alu).def).comps;
    n != 1 && !(n <= width && alu_is_swizzled_in_bounds(sh, alu, width as u32))
}

/// The default split of `lower_alu_instr_width` (:403-445): `None` when
/// the operation fits the width.
fn lower_split(b: &mut Builder, alu: InstrId, op: NirOp, ctrl: u8, width: u8) -> Result<Option<DefId>, MaliError> {
    let num_components = b.sh.def(b.sh.instr(alu).def).comps;
    let bits = b.sh.def(b.sh.instr(alu).def).bits;
    if num_components == 1 {
        return Ok(None);
    }
    let mut target_width = width;
    if num_components <= target_width {
        if alu_is_swizzled_in_bounds(b.sh, alu, target_width as u32) {
            return Ok(None);
        }
        target_width = num_components.div_ceil(2);
    }
    let info = op.info();
    let num_src = info.num_inputs as usize;
    let mut vec_srcs = [AluSrc::from(DefId::NONE); 16];
    let mut chan = 0;
    while chan < num_components {
        let components = target_width.min(num_components - chan);
        let mut srcs = [AluSrc::from(DefId::NONE); 4];
        for (i, s) in srcs.iter_mut().enumerate().take(num_src) {
            let orig = alu_src(b.sh, alu, i as u32);
            *s = orig;
            for j in 0..components as usize {
                let src_chan = if info.input_sizes[i] == 1 { 0 } else { chan as usize + j };
                s.swizzle[j] = orig.swizzle[src_chan];
            }
        }
        let lower = insert_alu(b, op, &srcs[..num_src], components, bits, ctrl)?;
        for k in 0..components {
            vec_srcs[(chan + k) as usize] = AluSrc::swz(lower, &[k]);
        }
        chan += target_width;
    }
    let vec = op_vec(num_components as u32).ok_or(MaliError::Defect(super::super::Defect::IrIndex))?;
    /* nir_builder_alu_instr_finish_and_insert: fp_math_ctrl masked by
     * the vec's valid bits (none). */
    let ctrl = b.fp_math_ctrl & vec.info().valid_fp_math_ctrl;
    insert_alu(b, vec, &vec_srcs[..num_components as usize], num_components, bits, ctrl).map(Some)
}

/// `nir_lower_alu_width(shader, bi_vectorize_filter, &gpu_id)` for v10:
/// true when an operation was split.
pub fn lower_alu_width(sh: &mut Shader) -> Result<bool, PassError> {
    /* Every refusal before the first change. */
    let mut block = sh.start_block();
    while !block.is_none() {
        refuse_block(sh, block)?;
        block = sh.block_cf_tree_next(block);
    }
    /* nir_shader_lower_instructions: nir_foreach_block_safe */
    let mut progress = false;
    let mut block = sh.start_block();
    while !block.is_none() {
        let next_block = sh.block_cf_tree_next(block);
        progress |= lower_block(sh, block)?;
        block = next_block;
    }
    Ok(sh.progress(progress, metadata::CONTROL_FLOW))
}

/// The refusals of one block's instructions.
fn refuse_block(sh: &Shader, block: super::BlockId) -> Result<(), PassError> {
    for i in sh.block_instrs(block) {
        let width = bi_vectorize_filter(sh, i);
        if inst_is_vector_alu(sh, i) && width != 0 {
            let Kind::Alu { op, .. } = sh.instr(i).kind else { continue };
            if switch_case(op)? == Case::Split && split_happens(sh, i, width) {
                let info = op.info();
                if info.input_sizes[..info.num_inputs as usize].iter().any(|&n| n >= 2) {
                    /* The split handles sources of the def's size or
                     * scalars only (:418-420). */
                    return Err(PassError::Refused {
                        pass: PASS,
                        shape: "a split of an operation with a vector source",
                    });
                }
            }
        }
    }
    Ok(())
}

/// One block's lowering: true when an operation was split.
fn lower_block(sh: &mut Shader, block: super::BlockId) -> Result<bool, PassError> {
    let mut progress = false;
    let mut i = sh.block_first_instr(block);
    while !i.is_none() {
        if !inst_is_vector_alu(sh, i) {
            i = sh.instr_next(i);
            continue;
        }
        let Kind::Alu { op, fp_math_ctrl, .. } = sh.instr(i).kind else { unreachable!("an ALU") };
        let width = bi_vectorize_filter(sh, i);
        let lowering = if width == 0 { Case::Leave } else { switch_case(op)? };
        let mut b = Builder::at(sh, Cursor::AfterInstr(i));
        b.fp_math_ctrl = fp_math_ctrl;
        let new_def = match lowering {
            Case::Leave => None,
            Case::Fdot => Some(lower_fdot(&mut b, i, op, fp_math_ctrl)?),
            Case::Reduction(chan, merge) => Some(lower_reduction(&mut b, i, op, chan, merge, fp_math_ctrl)?),
            Case::Split => lower_split(&mut b, i, op, fp_math_ctrl, width)?,
        };
        let Some(new_def) = new_def else {
            i = sh.instr_next(i);
            continue;
        };
        let old = sh.instr(i).def;
        sh.def_rewrite_uses(old, new_def);
        /* The walk goes on with the first new instruction. */
        let next = sh.instr_next(i);
        sh.instr_free_and_dce(i);
        progress = true;
        i = next;
    }
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    extern crate std;
    use std::vec;

    use super::super::parse::printed;
    use super::super::tests::{load, store, var};
    use super::super::{mode, AluSrc, Builder, Ix, NirIndex, NirIntrinsic, NirOp, Shader, Stage};
    use super::lower_alu_width;
    use crate::shaderc::online::arena::Arena;

    /// `gl_Position = mix(a, b, t);` (a, b vec4 attributes, t a float
    /// uniform) as Mesa 26.2.1 has it before the `nir_lower_alu_width` of
    /// `bi_optimize_loop` in `bifrost_preprocess_nir` (drawn with
    /// `NIR_DEBUG=print_vs` on the drm-shim).
    fn mix_before(sh: &mut Shader) {
        let a = var(sh, mode::SHADER_IN, 4, 1, "a");
        let bv = var(sh, mode::SHADER_IN, 4, 1, "b");
        let pos = var(sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let at = sh.after_impl();
        let mut b = Builder::at(sh, at);
        let ad = b.deref_var(a).unwrap();
        let al = load(&mut b, ad, 4);
        let bd = b.deref_var(bv).unwrap();
        let bl = load(&mut b, bd, 4);
        let z = b.imm(32, 0).unwrap();
        let ubo = [
            Ix::Set(NirIndex::Access, 0),
            Ix::Set(NirIndex::AlignMul, 1073741824),
            Ix::Set(NirIndex::AlignOffset, 0),
            Ix::Set(NirIndex::RangeBase, 0),
            Ix::Set(NirIndex::Range, 4),
        ];
        let t = b.intrinsic(NirIntrinsic::LoadUbo, 1, 32, &[z, z], &ubo).unwrap();
        let n = b.alu(NirOp::Fneg, &[al.into()]).unwrap();
        let d = b.alu(NirOp::Fadd, &[bl.into(), n.into()]).unwrap();
        let m = b.alu_comps(NirOp::Fmul, 4, &[AluSrc::swz(t, &[0, 0, 0, 0]), d.into()]).unwrap();
        let s = b.alu(NirOp::Fadd, &[al.into(), m.into()]).unwrap();
        let o = b.deref_var(pos).unwrap();
        store(&mut b, o, s, 4, 0xf);
    }

    /// Each vec4 operation splits into four scalars and a `vec4`; the next
    /// operation reads the `vec4`. Mesa's dump after the pass.
    #[test]
    fn vector_operations_split_as_mesa_splits_them() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        mix_before(&mut sh);
        assert!(printed(&mut sh).contains("    32x4   %8 = fmul %5.xxxx, %7\n"));
        assert_eq!(lower_alu_width(&mut sh), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a (shader_in highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = deref_var &b (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = load_const (0x00000000)
    32     %5 = @load_ubo (%4 (0x0), %4 (0x0)) (access=none, align_mul=1073741824, align_offset=0, range_base=0, range=4)
    32     %6 = fneg %1.x
    32     %7 = fneg %1.y
    32     %8 = fneg %1.z
    32     %9 = fneg %1.w
    32x4  %10 = vec4 %6, %7, %8, %9
    32    %11 = fadd %3.x, %10.x
    32    %12 = fadd %3.y, %10.y
    32    %13 = fadd %3.z, %10.z
    32    %14 = fadd %3.w, %10.w
    32x4  %15 = vec4 %11, %12, %13, %14
    32    %16 = fmul %5, %15.x
    32    %17 = fmul %5, %15.y
    32    %18 = fmul %5, %15.z
    32    %19 = fmul %5, %15.w
    32x4  %20 = vec4 %16, %17, %18, %19
    32    %21 = fadd %1.x, %20.x
    32    %22 = fadd %1.y, %20.y
    32    %23 = fadd %1.z, %20.z
    32    %24 = fadd %1.w, %20.w
    32x4  %25 = vec4 %21, %22, %23, %24
    32    %26 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%26, %25) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
        /* Everything is scalar or a vec now. */
        assert_eq!(lower_alu_width(&mut sh), Ok(false));
    }

    /// `gl_Position = vec4(dot(a, b), dot(a.xy, b.zw), 0.0, 1.0);`: each
    /// `fdot` becomes an `fmul` and `ffma_weak`s from the last lane down.
    /// Mesa's dumps before and after the pass (as above).
    #[test]
    fn fdot_becomes_an_ffma_chain_from_the_last_lane() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let a = var(&mut sh, mode::SHADER_IN, 4, 1, "a");
        let bv = var(&mut sh, mode::SHADER_IN, 4, 1, "b");
        let pos = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let zero = b.imm_f32(0.0).unwrap();
        let ad = b.deref_var(a).unwrap();
        let al = load(&mut b, ad, 4);
        let bd = b.deref_var(bv).unwrap();
        let bl = load(&mut b, bd, 4);
        let d4 = b.alu(NirOp::Fdot4, &[al.into(), bl.into()]).unwrap();
        let d2 = b.alu(NirOp::Fdot2, &[AluSrc::swz(al, &[0, 1]), AluSrc::swz(bl, &[2, 3])]).unwrap();
        let one = b.imm_f32(1.0).unwrap();
        let v = b.alu(NirOp::Vec4, &[d4.into(), d2.into(), zero.into(), one.into()]).unwrap();
        let o = b.deref_var(pos).unwrap();
        store(&mut b, o, v, 4, 0xf);
        let before = printed(&mut sh);
        assert!(before.contains("    32     %6 = fdot2 %2.xy, %4.zw\n"), "{before}");
        assert_eq!(lower_alu_width(&mut sh), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32     %0 = load_const (0x00000000 = 0.000000)
    32     %1 = deref_var &a (shader_in highp vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    32     %3 = deref_var &b (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = fmul %2.w, %4.w
    32     %6 = ffma_weak %2.z, %4.z, %5
    32     %7 = ffma_weak %2.y, %4.y, %6
    32     %8 = ffma_weak %2.x, %4.x, %7
    32     %9 = fmul %2.y, %4.w
    32    %10 = ffma_weak %2.x, %4.z, %9
    32    %11 = load_const (0x3f800000 = 1.000000)
    32x4  %12 = vec4 %8, %10, %0 (0x0), %11 (0x3f800000)
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%13, %12) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
    }

    /// `a.xyz == b.yzw` and `a.xy != b.zw` (`ball_fequal3`,
    /// `bany_fnequal2`, glsl_to_nir.cpp:2513-2556) become lane compares from
    /// the last lane down, merged into the earlier result with `iand` or
    /// `ior` (`lower_reduction`, nir_lower_alu_width.c:95-126); the
    /// fragment pipelines of the pairs with these reductions
    /// (deqp_arith_uniform_api_bool_compare_vs_none among them) reach
    /// Mesa's print at selection through this.
    #[test]
    fn a_reduction_becomes_lane_compares_from_the_last_lane() {
        let mut buf = vec![0u8; 1 << 16];
        let arena = Arena::new(&mut buf);
        let mut sh = Shader::new(&arena, Stage::Vertex).unwrap();
        let a = var(&mut sh, mode::SHADER_IN, 4, 1, "a");
        let bv = var(&mut sh, mode::SHADER_IN, 4, 1, "b");
        let pos = var(&mut sh, mode::SHADER_OUT, 4, 1, "gl_Position");
        let at = sh.after_impl();
        let mut b = Builder::at(&mut sh, at);
        let ad = b.deref_var(a).unwrap();
        let al = load(&mut b, ad, 4);
        let bd = b.deref_var(bv).unwrap();
        let bl = load(&mut b, bd, 4);
        let all = b.alu(NirOp::BallFequal3, &[AluSrc::swz(al, &[0, 1, 2]), AluSrc::swz(bl, &[1, 2, 3])]).unwrap();
        let any = b.alu(NirOp::BanyFnequal2, &[AluSrc::swz(al, &[0, 1]), AluSrc::swz(bl, &[2, 3])]).unwrap();
        let fa = b.alu(NirOp::B2f32, &[all.into()]).unwrap();
        let fb = b.alu(NirOp::B2f32, &[any.into()]).unwrap();
        let v = b.alu(NirOp::Vec4, &[fa.into(), fb.into(), fa.into(), fb.into()]).unwrap();
        let o = b.deref_var(pos).unwrap();
        store(&mut b, o, v, 4, 0xf);
        assert_eq!(lower_alu_width(&mut sh), Ok(true));
        let want = "
impl main {
    block b0:   // preds:
    32     %0 = deref_var &a (shader_in highp vec4)
    32x4   %1 = @load_deref (%0) (access=none)
    32     %2 = deref_var &b (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    1      %4 = feq %1.z, %3.w
    1      %5 = feq %1.y, %3.z
    1      %6 = iand %4, %5
    1      %7 = feq %1.x, %3.y
    1      %8 = iand %6, %7
    1      %9 = fneu %1.y, %3.w
    1     %10 = fneu %1.x, %3.z
    1     %11 = ior %9, %10
    32    %12 = b2f32 %8
    32    %13 = b2f32 %11
    32x4  %14 = vec4 %12, %13, %12, %13
    32    %15 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%15, %14) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}

";
        assert_eq!(printed(&mut sh), want);
    }

    /// A lowering this port lacks is a refusal by name. None of these
    /// opcodes is in `REACHABLE`, so the builder cannot make them; the
    /// choice itself is checked.
    #[test]
    fn an_unported_lowering_is_refused() {
        use super::super::PassError;
        use super::{switch_case, Case};
        for op in [NirOp::Fdph, NirOp::PackHalf2x16, NirOp::B32allFequal4, NirOp::Bfdot2] {
            assert!(matches!(switch_case(op), Err(PassError::Refused { pass: "nir_lower_alu_width", .. })), "{op:?}");
        }
        assert_eq!(switch_case(NirOp::Vec4), Ok(Case::Leave));
        assert_eq!(switch_case(NirOp::Pack64_2x32), Ok(Case::Leave));
        assert_eq!(switch_case(NirOp::Fdot3), Ok(Case::Fdot));
        assert_eq!(switch_case(NirOp::BallFequal4), Ok(Case::Reduction(NirOp::Feq, NirOp::Iand)));
        assert_eq!(switch_case(NirOp::BanyInequal2), Ok(Case::Reduction(NirOp::Ine, NirOp::Ior)));
        assert_eq!(switch_case(NirOp::Fadd), Ok(Case::Split));
        assert_eq!(switch_case(NirOp::Pack32_4x8), Ok(Case::Split));
    }

    /// Every block is walked, the IDVS `if`s' included.
    /// deqp_cfold2_zero_operand_rcp_inf (vertex), the nir_lower_alu_width of
    /// bifrost_postprocess_nir (bifrost_nir.c:1088).
    #[test]
    fn the_idvs_ifs_are_walked() {
        check(Stage::Vertex, THE_IDVS_IFS_ARE_WALKED_BEFORE, Some(THE_IDVS_IFS_ARE_WALKED_AFTER), &mut lower_alu_width);
    }

    const THE_IDVS_IFS_ARE_WALKED_BEFORE: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32x3   %0 = @load_viewport_scale
    32x3   %1 = @load_viewport_offset
    32     %2 = load_const (0x47000000 = 32768.000000)
    32x3   %3 = load_const (0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000)
    32x3   %4 = fmul %3 (0.000000, 0.000000, 0.000000), %0
    32x3   %5 = fadd %4, %1
    32     %6 = mov %5.z
    32     %7 = mov %5.y
    32     %8 = mov %5.x
    32x4   %9 = vec4 %8, %7, %6, %2 (0x47000000)
    32    %10 = @load_shader_output_pan
    32    %11 = load_const (0x00000001)
    32    %12 = iand %10, %11 (0x1)
    32    %13 = load_const (0x00000000)
    1     %14 = ine %12, %13 (0x0)
                // succs: b1 b2
    if %14 {
        block b1:   // preds: b0
        32x4  %15 = mov %9
        32    %16 = @load_idvs_output_buf_index_pan
        32    %17 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %18 = @lea_buf_pan (%17 (0x3d000000), %16)
        64    %19 = pack_64_2x32 %18
        64    %20 = load_const (0x0000000000000000)
        64    %21 = iadd %19, %20 (0x0)
        32    %22 = mov %15.x
        32    %23 = mov %22
                    @store_global (%23, %21) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %24 = mov %15.y
        32    %25 = mov %24
        64    %26 = load_const (0x0000000000000004)
        64    %27 = iadd %21, %26 (0x4)
                    @store_global (%25, %27) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %28 = mov %15.z
        32    %29 = mov %28
        64    %30 = load_const (0x0000000000000008)
        64    %31 = iadd %21, %30 (0x8)
                    @store_global (%29, %31) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %32 = mov %15.w
        32    %33 = mov %32
        64    %34 = load_const (0x000000000000000c = 12)
        64    %35 = iadd %21, %34 (0xc)
                    @store_global (%33, %35) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";

    const THE_IDVS_IFS_ARE_WALKED_AFTER: &str = r"decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32x3   %0 = @load_viewport_scale
    32x3   %1 = @load_viewport_offset
    32     %2 = load_const (0x47000000 = 32768.000000)
    32x3   %3 = load_const (0x00000000, 0x00000000, 0x00000000) = (0.000000, 0.000000, 0.000000)
    32     %4 = fmul %3 (0.000000, 0.000000, 0.000000).x, %0.x
    32     %5 = fmul %3 (0.000000, 0.000000, 0.000000).y, %0.y
    32     %6 = fmul %3 (0.000000, 0.000000, 0.000000).z, %0.z
    32x3   %7 = vec3 %4, %5, %6
    32     %8 = fadd %7.x, %1.x
    32     %9 = fadd %7.y, %1.y
    32    %10 = fadd %7.z, %1.z
    32x3  %11 = vec3 %8, %9, %10
    32    %12 = mov %11.z
    32    %13 = mov %11.y
    32    %14 = mov %11.x
    32x4  %15 = vec4 %14, %13, %12, %2 (0x47000000)
    32    %16 = @load_shader_output_pan
    32    %17 = load_const (0x00000001)
    32    %18 = iand %16, %17 (0x1)
    32    %19 = load_const (0x00000000)
    1     %20 = ine %18, %19 (0x0)
                // succs: b1 b2
    if %20 {
        block b1:   // preds: b0
        32    %21 = mov %15.x
        32    %22 = mov %15.y
        32    %23 = mov %15.z
        32    %24 = mov %15.w
        32x4  %25 = vec4 %21, %22, %23, %24
        32    %26 = @load_idvs_output_buf_index_pan
        32    %27 = load_const (0x3d000000 = 0.031250 = 1023410176)
        32x2  %28 = @lea_buf_pan (%27 (0x3d000000), %26)
        64    %29 = pack_64_2x32 %28
        64    %30 = load_const (0x0000000000000000)
        64    %31 = iadd %29, %30 (0x0)
        32    %32 = mov %25.x
        32    %33 = mov %32
                    @store_global (%33, %31) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %34 = mov %25.y
        32    %35 = mov %34
        64    %36 = load_const (0x0000000000000004)
        64    %37 = iadd %31, %36 (0x4)
                    @store_global (%35, %37) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %38 = mov %25.z
        32    %39 = mov %38
        64    %40 = load_const (0x0000000000000008)
        64    %41 = iadd %31, %40 (0x8)
                    @store_global (%39, %41) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
        32    %42 = mov %25.w
        32    %43 = mov %42
        64    %44 = load_const (0x000000000000000c = 12)
        64    %45 = iadd %31, %44 (0xc)
                    @store_global (%43, %45) (wrmask=x, access=istream-pan, align_mul=4, align_offset=0)
                    // succs: b3
    } else {
        block b2:  // preds: b0, succs: b3
    }
    block b3:  // preds: b1 b2, succs: b4
    block b4:
}
";
}
