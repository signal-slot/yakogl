// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Google, Inc.
// SPDX-FileCopyrightText: 2021 Advanced Micro Devices, Inc.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_mediump.c (nir_lower_mediump_io)
// Upstream-Copyright: Copyright (C) 2020 Google, Inc.
// Upstream-Copyright: Copyright (C) 2021 Advanced Micro Devices, Inc.
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `nir_lower_mediump_io` (nir_lower_mediump.c:36-151): mediump inputs and
//! outputs become 16-bit, as panfrost calls it on a fragment shader
//! (bifrost_nir.c:914-916: inputs and outputs, the varying mask
//! `~bi_fp32_varying_mask`, no 16-bit slots), step S7b.

use super::{
    metadata, AluType, Builder, Cursor, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, PassError, Shader, Stage,
};

type R<T> = Result<T, PassError>;

const PASS: &str = "nir_lower_mediump_io";

/// `VARYING_SLOT_VAR31` (shader_enums.h).
const VARYING_SLOT_VAR31: u8 = 63;
/// `FRAG_RESULT_DEPTH` (shader_enums.h).
const FRAG_RESULT_DEPTH: u8 = 0;

/// `nir_get_io_intrinsic` (nir_recompute_io_bases.c:31-59) for the IO
/// intrinsics snir has: whether `i` is an input load (`Some(true)`), an
/// output store (`Some(false)`), or neither, within `modes`.
fn io_intrinsic(sh: &Shader, i: InstrId, modes: u32) -> Option<bool> {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return None };
    match op {
        NirIntrinsic::LoadInput | NirIntrinsic::LoadInterpolatedInput if modes & super::mode::SHADER_IN != 0 => {
            Some(true)
        }
        NirIntrinsic::StoreOutput if modes & super::mode::SHADER_OUT != 0 => Some(false),
        _ => None,
    }
}

/// `nir_lower_mediump_io(nir, modes, varying_mask, false)`: a store of a
/// 32-bit float (`src_type` float32) that is mediump, or for a fragment
/// output a store of an `f2f32` result, stores an `f2fmp` made before it
/// and becomes float16; one of an int32 (`i2i32`) or a uint32 (`u2u32`)
/// stores an `i2imp` and becomes int16 or uint16; a mediump 32-bit float load becomes a 16-bit load
/// followed by an `f2f32` that its later uses read. A varying (an input
/// of a fragment shader) at a location up to `VARYING_SLOT_VAR31` whose
/// bit is not in `varying_mask` is left alone. `gl_FragDepth` is lowered
/// only when its store is mediump.
///
/// A 32-bit integer output store that is neither mediump nor an `i2i32`
/// (`u2u32`) result is left alone, as Mesa's. Refused: a mediump integer
/// load (Mesa's `i2i32` or `u2u32` of a 16-bit one), which no reference
/// has shown, a stage other than a fragment shader (the only stage
/// panfrost calls it on).
pub fn lower_mediump_io(sh: &mut Shader, modes: u32, varying_mask: u64) -> R<bool> {
    if sh.stage != Stage::Fragment {
        return Err(PassError::Refused { pass: PASS, shape: "a vertex shader" });
    }
    super::nir_builder::instructions_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        let Some(is_load) = io_intrinsic(sh, i, modes) else { return Ok(false) };
        let sem = sh.io_semantics(i).unwrap_or_default();
        /* a fragment shader: its inputs are varyings, its outputs not */
        let is_varying = is_load;
        if is_varying && sem.location <= VARYING_SLOT_VAR31 && varying_mask & (1u64 << sem.location) == 0 {
            return Ok(false);
        }
        if !is_load {
            let ty = sh.index(i, NirIndex::SrcType).unwrap_or(0);
            let upconvert_op = match AluType(ty as u8) {
                AluType::FLOAT32 => NirOp::F2f32,
                AluType::INT32 => NirOp::I2i32,
                AluType::UINT32 => NirOp::U2u32,
                _ => return Ok(false),
            };
            let val = sh.src_def(sh.instr_src(i, 0));
            let is_fragdepth = sem.location == FRAG_RESULT_DEPTH;
            let upconverted = matches!(sh.instr(sh.def_instr(val)).kind, Kind::Alu { op, .. } if op == upconvert_op);
            if !sem.medium_precision && (is_varying || is_fragdepth || !upconverted) {
                return Ok(false);
            }
            let convert = if upconvert_op == NirOp::F2f32 { NirOp::F2fmp } else { NirOp::I2imp };
            let mut b = Builder::at(sh, Cursor::BeforeInstr(i));
            let narrow = b.alu(convert, &[val.into()])?;
            let s = sh.instr_src(i, 0);
            sh.src_rewrite(s, narrow);
            sh.set_index(i, NirIndex::SrcType, (ty & !32) | 16);
        } else {
            if !sem.medium_precision {
                return Ok(false);
            }
            let ty = sh.index(i, NirIndex::DestType).unwrap_or(0);
            match AluType(ty as u8) {
                AluType::FLOAT32 => {}
                t if t.size() == 32 => return Err(PassError::Refused { pass: PASS, shape: "an integer input" }),
                _ => return Ok(false),
            }
            let d = sh.instr(i).def;
            sh.def_mut(d).bits = 16;
            sh.set_index(i, NirIndex::DestType, (ty & !32) | 16);
            let mut b = Builder::at(sh, Cursor::AfterInstr(i));
            let wide = b.alu(NirOp::F2f32, &[d.into()])?;
            sh.def_rewrite_uses_after(d, wide);
        }
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use super::super::parse::check;
    use super::super::{mode, Stage};
    use super::lower_mediump_io;

    /// A mediump colour output of a 32-bit value stores its `f2fmp`, as
    /// float16; the highp input stays. cmp_fne (fragment), Mesa's prints
    /// around `bifrost_postprocess_nir`'s `nir_lower_mediump_io`, cut to
    /// the store and what it reads (the other draw buffers' dead derefs
    /// and constants taken out).
    #[test]
    fn a_mediump_output_stores_its_f2fmp() {
        check(
            Stage::Fragment,
            r"decl_var shader_in INTERP_MODE_SMOOTH none highp vec2 VARYING_SLOT_VAR0 (VARYING_SLOT_VAR0.xy, 0, 0)
decl_var shader_out INTERP_MODE_NONE none mediump vec4 gl_FragData[0] (FRAG_RESULT_DATA0.xyzw, 0, 0)
impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    1      %4 = fneu %3.x, %3.y // preserve:inf,nan
    32     %5 = b2f32 %4
    32     %6 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %7 = load_const (0x00000000)
    32x3   %8 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32x4   %9 = vec4 %5, %8 (0x0, 0x0, 0x3f800000).x, %8 (0x0, 0x0, 0x3f800000).y, %8 (0x0, 0x0, 0x3f800000).z
                @store_output (%9, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float32, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
                // succs: b1
    block b1:
}
",
            Some(
                r"impl main {
    block b0:   // preds:
    32     %0 = deref_var &VARYING_SLOT_VAR0 (shader_in highp vec2)
    32x2   %1 = @load_barycentric_pixel (interp_mode=INTERP_MODE_SMOOTH)
    32     %2 = load_const (0x00000000)
    32x2   %3 = @load_interpolated_input (%1, %2 (0x0)) (base=16777216, component=0, dest_type=float32, io location=VARYING_SLOT_VAR0 slots=1)  // VARYING_SLOT_VAR0
    1      %4 = fneu %3.x, %3.y // preserve:inf,nan
    32     %5 = b2f32 %4
    32     %6 = deref_var &gl_FragData[0] (shader_out mediump vec4)
    32     %7 = load_const (0x00000000)
    32x3   %8 = load_const (0x00000000, 0x00000000, 0x3f800000) = (0.000000, 0.000000, 1.000000)
    32x4   %9 = vec4 %5, %8 (0x0, 0x0, 0x3f800000).x, %8 (0x0, 0x0, 0x3f800000).y, %8 (0x0, 0x0, 0x3f800000).z
    16x4  %10 = f2fmp %9
                @store_output (%10, %7 (0x0)) (base=0, range=1, wrmask=xyzw, component=0, src_type=float16, io location=FRAG_RESULT_DATA0 slots=1 mediump, xfb())  // gl_FragData[0]
                // succs: b1
    block b1:
}
",
            ),
            &mut |sh| lower_mediump_io(sh, mode::SHADER_IN | mode::SHADER_OUT, !0),
        );
    }
}
