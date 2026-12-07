// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Broadcom
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_undef.c
// Upstream-Copyright: Copyright (C) 2015 Broadcom (nir_lower_load_const_to_scalar.c,
//    nir_opt_undef.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_opt_undef`: a selection of an undefined value becomes a move of
//! the other one, a copy of undefined values becomes one `undef`, a store
//! drops the components it would write undefined, and an `undef` that ALU
//! operations read becomes NaN (read as a float) or 0.
//!
//! Panfrost runs it at the end of `bi_optimize_loop` (bifrost_nir.c:270),
//! after `nir_lower_io` (pan_shader.c) and in the GLSL linker's
//! `gl_nir_opts` (docs/notes/mali-shader-nir.md 5.1 L3, 5.4): the lanes a
//! constructor leaves undefined.
//!
//! Two walks, as Mesa's two `nir_shader_instructions_pass` (:337-342):
//! the uses first, then the `undef`s, every block in program order.
//!
//! `disallow_undef_to_nan` is what Mesa computes (:300-335): true when the
//! shader's source BLAKE3 is one of the eleven it lists (gputest/gimark and
//! Viewperf13 CATIA shaders) or `use_legacy_math_rules` is set (ARB
//! programs only, mesa/program/program.c:199). The caller knows the source,
//! so it passes the answer. The pass has no shape it refuses.

use super::super::{Defect, MaliError};
use super::nir_builder::{instructions_pass, mov_alu, vec};
use super::opcodes::op_is;
use super::{
    alu_type, metadata, op_is_vec, AluSrc, Builder, Cursor, DefId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp,
    PassError, Shader, SrcId,
};

type R<T> = Result<T, PassError>;

/// `nir_src_is_undef`.
fn is_undef(sh: &Shader, d: DefId) -> bool {
    matches!(sh.instr(sh.def_instr(d)).kind, Kind::Undef)
}

/// `nir_instr_remove`'s cursor (nir.h:4807-4818): after the previous
/// instruction, else at the block's start.
fn remove_cursor(sh: &mut Shader, i: InstrId) -> Cursor {
    let prev = sh.instr_prev(i);
    let c = if prev.is_none() { Cursor::BeforeBlock(sh.instr(i).block) } else { Cursor::AfterInstr(prev) };
    sh.instr_remove(i);
    c
}

/// `opt_undef_csel` (nir_opt_undef.c:44-63).
fn opt_undef_csel(sh: &mut Shader, alu: InstrId, op: NirOp) -> R<bool> {
    if op.info().algebraic_properties & op_is::SELECTION == 0 {
        return Ok(false);
    }
    for i in 1..=2 {
        if !is_undef(sh, sh.src_def(sh.instr_src(alu, i))) {
            continue;
        }
        let other = sh.instr_src(alu, if i == 1 { 2 } else { 1 });
        let src = AluSrc { def: sh.src_def(other), swizzle: sh.src(other).swizzle };
        let def = sh.instr(alu).def;
        let comps = sh.def(def).comps;
        let c = remove_cursor(sh, alu);
        let mut b = Builder::at(sh, c);
        let mov = mov_alu(&mut b, src, comps)?;
        sh.def_rewrite_uses(def, mov);
        return Ok(true);
    }
    Ok(false)
}

/// `op_is_mov_or_vec_or_pack_or_unpack` (:65-88).
fn is_mov_or_vec_or_pack_or_unpack(op: NirOp) -> bool {
    matches!(
        op.info().name,
        "pack_32_2x16"
            | "pack_32_2x16_split"
            | "pack_32_4x8"
            | "pack_32_4x8_split"
            | "pack_64_2x32"
            | "pack_64_2x32_split"
            | "pack_64_4x16"
            | "unpack_32_2x16"
            | "unpack_32_2x16_split_x"
            | "unpack_32_2x16_split_y"
            | "unpack_32_4x8"
            | "unpack_64_2x32"
            | "unpack_64_2x32_split_x"
            | "unpack_64_2x32_split_y"
            | "unpack_64_4x16"
    ) || op == NirOp::Mov
        || op_is_vec(op)
}

/// `opt_undef_vecN` (:90-110): a copy of undefined values only becomes one
/// `undef` before it.
fn opt_undef_vecn(sh: &mut Shader, alu: InstrId, op: NirOp) -> R<bool> {
    if !is_mov_or_vec_or_pack_or_unpack(op) {
        return Ok(false);
    }
    if !sh.instr_srcs(alu).all(|s| is_undef(sh, sh.src_def(s))) {
        return Ok(false);
    }
    let def = sh.instr(alu).def;
    let (comps, bits) = (sh.def(def).comps, sh.def(def).bits);
    let mut b = Builder::at(sh, Cursor::BeforeInstr(alu));
    let undef = b.undef(comps, bits)?;
    /* nir_def_replace */
    sh.def_rewrite_uses(def, undef);
    sh.instr_remove(alu);
    Ok(true)
}

/// `nir_get_undef_mask` (:112-136).
fn undef_mask(sh: &Shader, d: DefId) -> u32 {
    let i = sh.def_instr(d);
    match sh.instr(i).kind {
        Kind::Undef => (1u32 << sh.def(d).comps) - 1,
        /* A mov of an undef is opt_undef_vecN's. */
        Kind::Alu { op, .. } if op_is_vec(op) => (0..op.info().num_inputs as u32)
            .filter(|&n| is_undef(sh, sh.src_def(sh.instr_src(i, n))))
            .fold(0, |m, n| m | ((1u32 << sh.ssa_alu_instr_src_components(i, n)) - 1) << n),
        _ => 0,
    }
}

/// `opt_undef_store` (:142-179) for the stores of the intrinsic table.
fn opt_undef_store(sh: &mut Shader, i: InstrId, op: NirIntrinsic) -> bool {
    let arg = match op {
        NirIntrinsic::StoreDeref => 1,
        NirIntrinsic::StoreOutput | NirIntrinsic::StoreGlobal => 0,
        _ => return false,
    };
    let d = sh.src_def(sh.instr_src(i, arg));
    let Some(write_mask) = sh.index(i, NirIndex::WriteMask) else { return false };
    let write_mask = write_mask as u32;
    let undef = undef_mask(sh, d);
    if write_mask & undef == 0 {
        return false;
    }
    let write_mask = write_mask & !undef;
    if write_mask == 0 {
        sh.instr_remove(i);
    } else {
        sh.set_index(i, NirIndex::WriteMask, write_mask as i32);
    }
    true
}

/// `opt_undef_uses` (:283-296).
fn opt_undef_uses(sh: &mut Shader, i: InstrId) -> R<bool> {
    match sh.instr(i).kind {
        Kind::Alu { op, .. } => Ok(opt_undef_csel(sh, i, op)? || opt_undef_vecn(sh, i, op)?),
        Kind::Intrinsic { op, .. } => Ok(opt_undef_store(sh, i, op)),
        _ => Ok(false),
    }
}

/// What `visit_undef_use` (:191-237) learns of the uses.
#[derive(Default)]
struct VisitInfo {
    replace_undef_with_constant: bool,
    prefer_nan: bool,
    must_keep_undef: bool,
}

/// `visit_undef_use` (:191-237).
fn visit_undef_use(sh: &Shader, s: SrcId, info: &mut VisitInfo) {
    let super::Parent::Instr(user) = sh.src_parent(s) else {
        /* An `if` keeps it: nir_opt_dead_cf removes the branch. */
        info.must_keep_undef = true;
        return;
    };
    let Kind::Alu { op, .. } = sh.instr(user).kind else {
        /* Stores and phis keep undef. */
        info.must_keep_undef = true;
        return;
    };
    if is_mov_or_vec_or_pack_or_unpack(op) {
        info.must_keep_undef = true;
        return;
    }
    let oi = op.info();
    for n in 0..oi.num_inputs as u32 {
        if sh.instr_src(user, n) != s {
            continue;
        }
        info.replace_undef_with_constant = true;
        let is_mul_add_z = matches!(op.info().name, "ffmaz" | "fmadz");
        if oi.input_types[n as usize] & alu_type::FLOAT != 0
            && op.info().name != "fmulz"
            && (!is_mul_add_z || n == 2)
            && op.info().name != "pack_half_2x16_rtz_split"
        {
            info.prefer_nan = true;
        }
    }
}

/// `replace_ssa_undef` (:246-281).
fn replace_ssa_undef(sh: &mut Shader, i: InstrId, disallow_undef_to_nan: bool) -> R<bool> {
    if !matches!(sh.instr(i).kind, Kind::Undef) {
        return Ok(false);
    }
    let def = sh.instr(i).def;
    let mut info = VisitInfo::default();
    for s in sh.foreach_use_including_if(def) {
        visit_undef_use(sh, s, &mut info);
    }
    if info.must_keep_undef || !info.replace_undef_with_constant {
        return Ok(false);
    }
    let (comps, bits) = (sh.def(def).comps, sh.def(def).bits);
    let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
    /* NaN for a float use (nir_imm_floatN_t(NAN): x86's quiet NaN, and
     * _mesa_float_to_half of it for 16 bits), else 0. */
    let value = if info.prefer_nan && !disallow_undef_to_nan {
        match bits {
            16 => 0x7e00,
            32 => 0x7fc0_0000,
            64 => 0x7ff8_0000_0000_0000,
            /* nir_const_value_for_float: unreachable (nir.c:1578). */
            _ => return Err(PassError::Mali(MaliError::Defect(Defect::IrIndex))),
        }
    } else {
        0
    };
    let mut replacement = b.imm(bits, value)?;
    if comps > 1 {
        /* nir_replicate */
        let copies = [replacement; 4];
        replacement = vec(&mut b, &copies[..comps as usize])?;
    }
    /* nir_def_replace */
    sh.def_rewrite_uses(def, replacement);
    sh.instr_remove(i);
    Ok(true)
}

/// `nir_opt_undef` (:298-345): true when anything changed.
pub fn opt_undef(sh: &mut Shader, disallow_undef_to_nan: bool) -> R<bool> {
    let mut progress = instructions_pass(sh, metadata::CONTROL_FLOW, &mut opt_undef_uses)?;
    progress |=
        instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| replace_ssa_undef(sh, i, disallow_undef_to_nan))?;
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::Stage;
    use super::opt_undef;

    /// A `mov` of an undefined lane becomes one scalar `undef`, put at the
    /// top of the impl as `nir_undef` puts it. vsarith_partial_varying
    /// (vertex), the 5th nir_opt_undef of the stream.
    #[test]
    fn a_mov_of_undef_becomes_an_undef_at_the_top() {
        check(Stage::Vertex, PARTIAL_VS_BEFORE, Some(PARTIAL_VS_AFTER), &mut |sh| opt_undef(sh, false));
    }

    /// The stores drop the lane their `vec4` leaves undefined.
    /// vsarith_partial_varying (fragment), the 9th nir_opt_undef.
    #[test]
    fn stores_drop_undefined_lanes() {
        check(Stage::Fragment, PARTIAL_FS_BEFORE, Some(PARTIAL_FS_AFTER), &mut |sh| opt_undef(sh, false));
    }

    /// A `bcsel` with an undefined side is a `mov` of the other side.
    /// deqp_cfold2_zero_operand_inot (vertex), the 2nd nir_opt_undef.
    #[test]
    fn a_select_of_undef_is_the_other_side() {
        check(Stage::Vertex, INOT_BEFORE, Some(INOT_AFTER), &mut |sh| opt_undef(sh, false));
    }

    /// An `undef` that float operations read becomes a NaN, replicated to
    /// its four lanes. Mesa's NIR before and after the 1st nir_opt_undef of
    /// the vertex shader
    /// `attribute vec4 a; void main() { vec4 v; v.x = a.x; gl_Position = v * 2.0; }`
    /// (drm_shim_ref.sh run, NIR_DEBUG=print_vs, no committed pair).
    #[test]
    fn an_undef_read_as_a_float_becomes_nan() {
        check(Stage::Vertex, NAN_BEFORE, Some(NAN_AFTER), &mut |sh| opt_undef(sh, false));
    }

    /// An `undef` only a `vec` reads stays: no progress, as Mesa printed no
    /// NIR after the 8th nir_opt_undef of alu_flatlast (vertex).
    #[test]
    fn an_undef_a_vec_reads_stays() {
        check(Stage::Vertex, FLATLAST_SAME, None, &mut |sh| opt_undef(sh, false));
    }

    const PARTIAL_VS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_coords (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec2 tt (VARYING_SLOT_VAR1.xy, 0, 0)
impl main {
    block b0:   // preds:
    32x2   %0 = undefined
    32     %1 = load_const (0x00000000)
    32x4   %2 = @load_input (%1 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32x4   %3 = @load_input (%1 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_coords
    32     %4 = mov %2.x
                @store_output (%4, %1 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %5 = mov %2.y
                @store_output (%5, %1 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %6 = mov %2.z
                @store_output (%6, %1 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %7 = mov %2.w
                @store_output (%7, %1 (0x0)) (base=0, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %8 = mov %3.x
                @store_output (%8, %1 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
    32     %9 = mov %3.y
                @store_output (%9, %1 (0x0)) (base=1, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
    32    %10 = mov %3.z
                @store_output (%10, %1 (0x0)) (base=1, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
    32    %11 = mov %3.w
                @store_output (%11, %1 (0x0)) (base=1, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
                @store_output (%9, %1 (0x0)) (base=2, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump, xfb())  // tt
    32    %12 = mov %0.y
                @store_output (%12, %1 (0x0)) (base=2, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump, xfb())  // tt
                // succs: b1
    block b1:
}
";
    const PARTIAL_VS_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = undefined
    32x2   %1 = undefined
    32     %2 = load_const (0x00000000)
    32x4   %3 = @load_input (%2 (0x0)) (base=0, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC0 slots=1)  // a_position
    32x4   %4 = @load_input (%2 (0x0)) (base=1, range=1, component=0, dest_type=float32, io location=VERT_ATTRIB_GENERIC1 slots=1)  // a_coords
    32     %5 = mov %3.x
                @store_output (%5, %2 (0x0)) (base=0, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %6 = mov %3.y
                @store_output (%6, %2 (0x0)) (base=0, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %7 = mov %3.z
                @store_output (%7, %2 (0x0)) (base=0, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %8 = mov %3.w
                @store_output (%8, %2 (0x0)) (base=0, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_POS slots=1, xfb())  // gl_Position
    32     %9 = mov %4.x
                @store_output (%9, %2 (0x0)) (base=1, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
    32    %10 = mov %4.y
                @store_output (%10, %2 (0x0)) (base=1, range=0, wrmask=x, component=1, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
    32    %11 = mov %4.z
                @store_output (%11, %2 (0x0)) (base=1, range=0, wrmask=x, component=2, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
    32    %12 = mov %4.w
                @store_output (%12, %2 (0x0)) (base=1, range=0, wrmask=x, component=3, src_type=float32, io location=VARYING_SLOT_VAR0 slots=1 mediump, xfb())  // v_coords
                @store_output (%10, %2 (0x0)) (base=2, range=0, wrmask=x, component=0, src_type=float32, io location=VARYING_SLOT_VAR1 slots=1 mediump, xfb())  // tt
                // succs: b1
    block b1:
}
";
    const PARTIAL_FS_BEFORE: &str = r"decl_var shader_in INTERP_MODE_SMOOTH none mediump vec4 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[1] (FRAG_RESULT_DATA1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[2] (FRAG_RESULT_DATA2.xyzw, 2, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[3] (FRAG_RESULT_DATA3.xyzw, 3, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[4] (FRAG_RESULT_DATA4.xyzw, 4, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[5] (FRAG_RESULT_DATA5.xyzw, 5, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[6] (FRAG_RESULT_DATA6.xyzw, 6, 0)
decl_var shader_out INTERP_MODE_NONE none vec4 gl_FragData[7] (FRAG_RESULT_DATA7.xyzw, 7, 0)
impl main {
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16     %3 = f2fmp %2.y
    16     %4 = f2fmp %0
    16     %5 = f2fmp %2.z
    16     %6 = f2fmp %2.w
    32x4   %7 = vec4 %2.y, %0, %2.z, %2.w
    32     %8 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%8, %7) (wrmask=xyzw, access=none)
    32     %9 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%9, %7) (wrmask=xyzw, access=none)
    32    %10 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%10, %7) (wrmask=xyzw, access=none)
    32    %11 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%11, %7) (wrmask=xyzw, access=none)
    32    %12 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%12, %7) (wrmask=xyzw, access=none)
    32    %13 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%13, %7) (wrmask=xyzw, access=none)
    32    %14 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%14, %7) (wrmask=xyzw, access=none)
    32    %15 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%15, %7) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const PARTIAL_FS_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = deref_var &VARYING_SLOT_VAR0 (shader_in mediump vec4)
    32x4   %2 = @load_deref (%1) (access=none)
    16     %3 = f2fmp %2.y
    16     %4 = f2fmp %0
    16     %5 = f2fmp %2.z
    16     %6 = f2fmp %2.w
    32x4   %7 = vec4 %2.y, %0, %2.z, %2.w
    32     %8 = deref_var &gl_FragData[0] (shader_out mediump vec4)
                @store_deref (%8, %7) (wrmask=xzw, access=none)
    32     %9 = deref_var &gl_FragData[1] (shader_out vec4)
                @store_deref (%9, %7) (wrmask=xzw, access=none)
    32    %10 = deref_var &gl_FragData[2] (shader_out vec4)
                @store_deref (%10, %7) (wrmask=xzw, access=none)
    32    %11 = deref_var &gl_FragData[3] (shader_out vec4)
                @store_deref (%11, %7) (wrmask=xzw, access=none)
    32    %12 = deref_var &gl_FragData[4] (shader_out vec4)
                @store_deref (%12, %7) (wrmask=xzw, access=none)
    32    %13 = deref_var &gl_FragData[5] (shader_out vec4)
                @store_deref (%13, %7) (wrmask=xzw, access=none)
    32    %14 = deref_var &gl_FragData[6] (shader_out vec4)
                @store_deref (%14, %7) (wrmask=xzw, access=none)
    32    %15 = deref_var &gl_FragData[7] (shader_out vec4)
                @store_deref (%15, %7) (wrmask=xzw, access=none)
                // succs: b1
    block b1:
}
";
    const INOT_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a_position (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 a_coords (VERT_ATTRIB_GENERIC1.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec3 v_color (VARYING_SLOT_VAR0.xyz, 0, 0)
impl main {
    block b0:   // preds:
    16x2   %0 = undefined
    16     %1 = load_const (0x3800 = 0.500000)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &a_position (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &a_coords (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x2   %7 = f2fmp %6.xy
    1      %8 = load_const (true)
    1x2    %9 = load_const (true, false)
    16x2  %10 = bcsel %9 (true, false), %7.xx, %0
    16x2  %11 = fmul %7.yx, %1 (0.500000).xx
    1x2   %12 = load_const (false, true)
    16x2  %13 = bcsel %12 (false, true), %11.xx, %10
    16x2  %14 = load_const (0x3c00, 0x3c00) = (1.000000, 1.000000) = (15360, 15360)
    16    %15 = fadd %13.x, %13.y
    32    %16 = deref_var &v_color (shader_out mediump vec3)
    32x3  %17 = f2f32 %15.xxx
                @store_deref (%16, %17) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}
";
    const INOT_AFTER: &str = r"impl main {
    block b0:   // preds:
    16x2   %0 = undefined
    16     %1 = load_const (0x3800 = 0.500000)
    32     %2 = deref_var &gl_Position (shader_out highp vec4)
    32     %3 = deref_var &a_position (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
                @store_deref (%2, %4) (wrmask=xyzw, access=none)
    32     %5 = deref_var &a_coords (shader_in highp vec4)
    32x4   %6 = @load_deref (%5) (access=none)
    16x2   %7 = f2fmp %6.xy
    1      %8 = load_const (true)
    1x2    %9 = load_const (true, false)
    16x2  %10 = mov %7.xx
    16x2  %11 = fmul %7.yx, %1 (0.500000).xx
    1x2   %12 = load_const (false, true)
    16x2  %13 = bcsel %12 (false, true), %11.xx, %10
    16x2  %14 = load_const (0x3c00, 0x3c00) = (1.000000, 1.000000) = (15360, 15360)
    16    %15 = fadd %13.x, %13.y
    32    %16 = deref_var &v_color (shader_out mediump vec3)
    32x3  %17 = f2f32 %15.xxx
                @store_deref (%16, %17) (wrmask=xyz, access=none)
                // succs: b1
    block b1:
}
";
    const NAN_BEFORE: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 a (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32x4   %0 = undefined
    32     %1 = load_const (0x40000000 = 2.000000)
    32     %2 = deref_var &a (shader_in highp vec4)
    32x4   %3 = @load_deref (%2) (access=none)
    32     %4 = fmul %3.x, %1 (2.000000)
    32     %5 = fmul %0.y, %1 (2.000000)
    32     %6 = fmul %0.z, %1 (2.000000)
    32     %7 = fmul %0.w, %1 (2.000000)
    32x4   %8 = vec4 %4, %5, %6, %7
    32     %9 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%9, %8) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const NAN_AFTER: &str = r"impl main {
    block b0:   // preds:
    32     %0 = load_const (0x7fc00000 = nan)
    32x4   %1 = vec4 %0 (0x7fc00000), %0 (0x7fc00000), %0 (0x7fc00000), %0 (0x7fc00000)
    32     %2 = load_const (0x40000000 = 2.000000)
    32     %3 = deref_var &a (shader_in highp vec4)
    32x4   %4 = @load_deref (%3) (access=none)
    32     %5 = fmul %4.x, %2 (2.000000)
    32     %6 = fmul %1.y, %2 (2.000000)
    32     %7 = fmul %1.z, %2 (2.000000)
    32     %8 = fmul %1.w, %2 (2.000000)
    32x4   %9 = vec4 %5, %6, %7, %8
    32    %10 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%10, %9) (wrmask=xyzw, access=none)
                // succs: b1
    block b1:
}
";
    const FLATLAST_SAME: &str = r"decl_var shader_in INTERP_MODE_NONE none highp vec4 pos (VERT_ATTRIB_GENERIC0.xyzw, 0, 0)
decl_var shader_in INTERP_MODE_NONE none highp vec4 col (VERT_ATTRIB_GENERIC1.xyzw, 1, 0)
decl_var shader_out INTERP_MODE_NONE none highp vec4 gl_Position (VARYING_SLOT_POS.xyzw, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 v_flat (VARYING_SLOT_VAR0.xyzw, 1, 0)
impl main {
    block b0:   // preds:
    32     %0 = undefined
    32     %1 = undefined
    32     %2 = undefined
    32     %3 = undefined
    32     %4 = load_const (0x40800000 = 4.000000)
    32     %5 = load_const (0x3f000000 = 0.500000)
    32     %6 = deref_var &col (shader_in highp vec4)
    32x4   %7 = @load_deref (%6) (access=none)
    32     %8 = fmul %7.w, %4 (4.000000)
    32     %9 = fadd %8, %5 (0.500000)
    32    %10 = f2u32 %9
    32    %11 = deref_var &pos (shader_in highp vec4)
    32x4  %12 = @load_deref (%11) (access=none)
    32    %13 = deref_var &gl_Position (shader_out highp vec4)
                @store_deref (%13, %12) (wrmask=xyzw, access=none)
    32    %14 = deref_var &v_flat (shader_out mediump vec4)
    32x4  %15 = vec4 %7.x, %7.y, %7.z, %3
                @store_deref (%14, %15) (wrmask=xyz, access=none)
    32    %16 = u2f32 %10
    32    %17 = load_const (0x3e800000 = 0.250000)
    32    %18 = fmul %16, %17 (0.250000)
    32x4  %19 = vec4 %2, %1, %0, %18
                @store_deref (%14, %19) (wrmask=w, access=none)
                // succs: b1
    block b1:
}
";
}
