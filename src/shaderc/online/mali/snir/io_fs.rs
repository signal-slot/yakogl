// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2020 Mike Blumenkrantz
// SPDX-FileCopyrightText: 2023 Collabora, Ltd.
// SPDX-FileCopyrightText: 2025 Collabora, Ltd.
// SPDX-FileCopyrightText: 2026 Collabora, Ltd.
// Derived from Mesa 26.2.1 src/compiler/nir/nir_lower_fragcolor.c,
// src/gallium/drivers/panfrost/pan_nir_remove_fragcolor_stores.c,
// src/panfrost/compiler/pan_nir_lower_fs_inputs.c and
// pan_nir_lower_fs_outputs.c
// (MIT; holders from those files' headers). The upstream
// part stays under its licence (LICENSES/MIT.txt); our changes are
// Apache-2.0. See NOTICE.
//! The fragment shader's IO lowering on the shader NIR: step S9b of
//! docs/notes/mali-shader-nir.md (its section 5, rows D1, C1, C9 and C10).
//!
//! Four Mesa passes, each a port with Mesa's visiting order
//! (`nir_shader_intrinsics_pass`: blocks, then instructions, the next one
//! taken before the callback, nir_builder.h:153-172) and Mesa's
//! instructions in Mesa's order:
//!
//! - `nir_lower_fragcolor` (`pan_shader.c:555-562`, at create time):
//!   the store to gl_FragColor becomes a store to gl_FragData[0] and a copy
//!   to each other draw buffer;
//! - `panfrost_nir_remove_fragcolor_stores` (`pan_shader.c:139-142`):
//!   the stores past the framebuffer's colour buffers go;
//! - `pan_nir_lower_fs_inputs` (`bifrost_nir.c:927-928`): varying loads
//!   become `load_var_buf_pan`;
//! - `pan_nir_lower_fs_outputs` (`bifrost_nir.c:940`): the colour store
//!   goes through a local and ends in `atest_pan` and `blend_pan`.
//!
//! What a pass does not port is a refusal by name ([`IoFsError::Refused`]),
//! checked before the pass changes anything, so a refused shader is left
//! as it was. Each pass also refuses an instruction it does not know
//! (a texture look-up, an intrinsic outside [`KNOWN`]: discard, a system
//! value), since no Mesa dump of this step has checked the pass with one.

use super::super::MaliError;
use super::nir_builder::{intrinsics_pass, store_var};
use super::{metadata, mode, BlockId, Builder, Cursor, InstrId, Kind, NirIndex, NirIntrinsic, Shader, Stage, Var};

/// `gl_frag_result` (shader_enums.h).
pub const FRAG_RESULT_DEPTH: u8 = 0;
pub const FRAG_RESULT_STENCIL: u8 = 1;
pub const FRAG_RESULT_COLOR: u8 = 2;
pub const FRAG_RESULT_SAMPLE_MASK: u8 = 3;
pub const FRAG_RESULT_DATA0: u8 = 4;
/// Why a pass stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IoFsError {
    /// A shape `pass` (Mesa's name) does not port. The shader is unchanged.
    Refused {
        pass: &'static str,
        shape: &'static str,
    },
    Mali(MaliError),
}

impl From<MaliError> for IoFsError {
    fn from(e: MaliError) -> IoFsError {
        IoFsError::Mali(e)
    }
}

type R<T> = Result<T, IoFsError>;

/// The intrinsics these passes find or make. Any other one is refused.
pub const KNOWN: [NirIntrinsic; 12] = [
    NirIntrinsic::LoadDeref,
    NirIntrinsic::StoreDeref,
    NirIntrinsic::LoadInput,
    NirIntrinsic::LoadInterpolatedInput,
    NirIntrinsic::LoadBarycentricPixel,
    NirIntrinsic::LoadUbo,
    NirIntrinsic::StoreOutput,
    NirIntrinsic::LoadVarBufPan,
    NirIntrinsic::LoadCumulativeCoveragePan,
    NirIntrinsic::AtestPan,
    NirIntrinsic::LoadBlendDescriptorPan,
    NirIntrinsic::BlendPan,
];

/// The `shader_info` fields [`nir_lower_fragcolor`] keeps up to date.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FsInfo {
    /// `outputs_written`: bit `FRAG_RESULT_*` per output.
    pub outputs_written: u64,
    /// `num_outputs`: the next output's `driver_location`.
    pub num_outputs: u32,
}

// ---- helpers ----

/// The intrinsic's opcode, `None` for another kind of instruction.
fn intrinsic_op(sh: &Shader, i: InstrId) -> Option<NirIntrinsic> {
    match sh.instr(i).kind {
        Kind::Intrinsic { op, .. } => Some(op),
        _ => None,
    }
}

/// Refuses the first instruction `pass` was not checked with: a texture
/// look-up, or an intrinsic outside [`KNOWN`] (by its name). The blocks in
/// program order (`nir_foreach_block`).
fn known_instructions(sh: &Shader, pass: &'static str) -> R<()> {
    let mut b: BlockId = sh.start_block();
    while !b.is_none() {
        for i in sh.block_instrs(b) {
            match sh.instr(i).kind {
                Kind::Tex(_) => return Err(IoFsError::Refused { pass, shape: "a texture look-up" }),
                Kind::Intrinsic { op, .. } if !KNOWN.contains(&op) => {
                    return Err(IoFsError::Refused { pass, shape: op.name() })
                }
                _ => {}
            }
        }
        b = sh.block_cf_tree_next(b);
    }
    Ok(())
}

fn index(sh: &Shader, i: InstrId, idx: NirIndex) -> i32 {
    sh.index(i, idx).unwrap_or(0)
}

// ---- nir_lower_fragcolor ----

const FRAG_DATA_NAMES: [&str; 8] = [
    "gl_FragData[0]",
    "gl_FragData[1]",
    "gl_FragData[2]",
    "gl_FragData[3]",
    "gl_FragData[4]",
    "gl_FragData[5]",
    "gl_FragData[6]",
    "gl_FragData[7]",
];

/// `nir_lower_fragcolor` (nir_lower_fragcolor.c:50-101): each
/// `store_deref` to the gl_FragColor output makes that output
/// gl_FragData[0] (`FRAG_RESULT_DATA0`) and, after the store, stores the
/// same value with the same write mask to `max_draw_buffers - 1` new
/// outputs gl_FragData[1..], each with the next `driver_location`.
/// Panfrost calls it with 8, or 1 for a dual-source colour
/// (pan_shader.c:555-562).
///
/// Not ported: the variable's `data.index` (dual-source blending). [`Var`]
/// has no index, so the outputs are index 0, "gl_FragData[n]". Refused: an
/// output stored through an array element (gl_FragData), and more than 8
/// draw buffers.
pub fn nir_lower_fragcolor(sh: &mut Shader, max_draw_buffers: u32, info: &mut FsInfo) -> R<bool> {
    const PASS: &str = "nir_lower_fragcolor";
    if sh.stage != Stage::Fragment {
        return Ok(false);
    }
    if max_draw_buffers as usize > FRAG_DATA_NAMES.len() {
        return Err(IoFsError::Refused { pass: PASS, shape: "more than 8 draw buffers" });
    }
    known_instructions(sh, PASS)?;
    intrinsics_pass(sh, metadata::NONE, &mut |sh, i| {
        if intrinsic_op(sh, i) != Some(NirIntrinsic::StoreDeref) {
            return Ok(false);
        }
        let di = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
        match sh.instr(di).kind {
            Kind::Deref(d) if d.deref_type != super::DerefType::Var && d.modes & mode::SHADER_OUT != 0 => {
                Err(IoFsError::Refused { pass: PASS, shape: "an output stored through an array element (gl_FragData)" })
            }
            _ => Ok(false),
        }
    })?;

    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| lower_fragcolor_intrin(sh, i, max_draw_buffers, info))
}

/// `lower_fragcolor_intrin` (nir_lower_fragcolor.c:50-90).
fn lower_fragcolor_intrin(sh: &mut Shader, instr: InstrId, max_draw_buffers: u32, info: &mut FsInfo) -> R<bool> {
    if intrinsic_op(sh, instr) != Some(NirIntrinsic::StoreDeref) {
        return Ok(false);
    }
    /* nir_intrinsic_get_var(instr, 0) */
    let deref = sh.def_instr(sh.src_def(sh.instr_src(instr, 0)));
    let Kind::Deref(d) = sh.instr(deref).kind else { return Ok(false) };
    let out = d.var;
    let v = *sh.var(out);
    if v.location != FRAG_RESULT_COLOR as i32 || v.mode != mode::SHADER_OUT {
        return Ok(false);
    }
    let frag_color = sh.src_def(sh.instr_src(instr, 1));

    /* nir_variable_set_name; translate gl_FragColor -> gl_FragData */
    let var = sh.var_mut(out);
    var.name = FRAG_DATA_NAMES[0];
    var.location = FRAG_RESULT_DATA0 as i32;
    let writemask = index(sh, instr, NirIndex::WriteMask) as u32;
    info.outputs_written &= !(1u64 << FRAG_RESULT_COLOR);
    info.outputs_written |= 1u64 << FRAG_RESULT_DATA0;

    let mut b = Builder::at(sh, Cursor::AfterInstr(instr));
    for i in 1..max_draw_buffers {
        let out_color = b.sh.var_create(Var {
            mode: mode::SHADER_OUT,
            ty: v.ty,
            precision: 0,
            location: FRAG_RESULT_DATA0 as i32 + i as i32,
            location_frac: v.location_frac,
            driver_location: info.num_outputs,
            name: FRAG_DATA_NAMES[i as usize],
        })?;
        info.num_outputs += 1;
        store_var(&mut b, out_color, frag_color, writemask)?;
        info.outputs_written |= 1u64 << (FRAG_RESULT_DATA0 as u32 + i);
    }
    Ok(true)
}

// ---- panfrost_nir_remove_fragcolor_stores ----

/// `panfrost_nir_remove_fragcolor_stores`
/// (pan_nir_remove_fragcolor_stores.c:9-32): removes each `store_output`
/// to `FRAG_RESULT_DATA0 + n` with `n >= nr_cbufs`. Panfrost calls it with
/// the framebuffer's `nr_cbufs_for_fragcolor` when that is not 0
/// (pan_shader.c:139-142).
pub fn panfrost_nir_remove_fragcolor_stores(sh: &mut Shader, nr_cbufs: u32) -> R<bool> {
    known_instructions(sh, "panfrost_nir_remove_fragcolor_stores")?;
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| {
        if intrinsic_op(sh, i) != Some(NirIntrinsic::StoreOutput) {
            return Ok(false);
        }
        let location = sh.io_semantics(i).unwrap_or_default().location as u32;
        if location >= FRAG_RESULT_DATA0 as u32 && location - FRAG_RESULT_DATA0 as u32 >= nr_cbufs {
            sh.instr_remove(i);
            Ok(true)
        } else {
            Ok(false)
        }
    })
}
