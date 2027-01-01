// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The colour load of a kept RGBA8 frame (`PVR_INTERNAL_FBLOAD`): the texel
//! under the pixel, copied to the pixel's output register.
//!
//! The source is tools/shaders/internal/es/fbload.frag. Compiled as GLSL it
//! spends most of its groups on the position: `gl_FragCoord` picks the pixel
//! or the sample registers at run time and mirrors y, `u_flip` mirrors it
//! back, and `texelFetch` goes through integers to the texel's centre,
//! `float(int(p)) + 0.5`. The registers `x_p` / `y_p` already hold that
//! centre, in the target's memory order, at every sample of the pixel; GLSL
//! has no name for them. So the change is made to the selected program
//! ([`chain::compile_fragment_rewritten`], as `ms_load` does): the fetch
//! takes the two registers as its coordinate and nothing else of the
//! position is computed.
//!
//! The level word goes too: the target is bound with one level, and the
//! coordinate moves one texel a pixel. Mesa's own load (26.2.1
//! src/imagination/vulkan/pvr_usc.c, `pvr_uscgen_loadop`) is this fetch:
//! `nncoords`, the fragment position as it is, no level.
//!
//! The row in src/pvr/internal.rs keeps the source's own record, `u_flip`
//! and the y pair included, though the program reads neither:
//! `record_frame_quad` (src/pvr/backend.rs) binds them by it. The pack and the output move stay two groups, because
//! `pixel_output_bytes` there finds the move to redirect it.

use super::chain::{self, ChainError};
use super::sel::{Bank, MachineOp, Mods, OpType, SelDst, SelGroup, SelOp, SelSrc, SmpLod, VReg};
use super::select::Selected;
use crate::shaderc::online::arena::Arena;
use crate::shaderc::ShcShader;

/// The pixel centre's special registers (Mesa `pco_isa.py`; `select.rs`'s
/// `SR_X_P`, `SR_Y_P`).
const SR_XY_P: [u16; 2] = [97, 100];

/// The selected program's change: everything before its one plain level-0
/// fetch is replaced by the reads of the pixel centre. Refused when the
/// program is anything else, or when a later group or an output still reads
/// what was dropped.
fn own_texel_fetch<'b>(sel: Selected<'b>, a: &'b Arena<'b>) -> Result<Selected<'b>, ChainError> {
    let refuse = ChainError::Build(super::assemble::BuildError::Unsupported(
        "a frame load whose source is not one plain texelFetch written out",
    ));
    let mut fetches =
        sel.groups.iter().enumerate().filter(|(_, g)| matches!(g.op, SelOp::Sample { .. })).map(|(i, _)| i);
    let (Some(at), None) = (fetches.next(), fetches.next()) else { return Err(refuse) };
    let SelOp::Sample {
        binding,
        proj: false,
        lod: SmpLod::Replace,
        fetch: true,
        offset: None,
        cube: false,
        layer: false,
        gather: false,
        ms: false,
    } = sel.groups[at].op
    else {
        return Err(refuse);
    };
    let (before, after) = (&sel.groups[..at], &sel.groups[at + 1..]);
    let dropped = |s: &SelSrc| match s {
        SelSrc::Virtual { v, .. } => before.iter().any(|g| g.dst == Some(SelDst::Virtual(*v))),
        _ => false,
    };
    let reads_dropped = after.iter().flat_map(|g| g.srcs.iter().flatten()).any(dropped)
        || sel.outputs.iter().flat_map(|(_, c)| c.iter().flatten()).any(dropped);
    let iterates = sel.inputs.iter().any(|(_, c)| c.iter().any(Option::is_some));
    if reads_dropped || iterates || sel.discard.is_some() {
        return Err(refuse);
    }
    let xy = [VReg(sel.vregs), VReg(sel.vregs + 1)];
    let read = |k: usize| SelGroup {
        op: SelOp::Machine(MachineOp::MovS1),
        ty: OpType::U32,
        dst: Some(SelDst::Virtual(xy[k])),
        srcs: [Some(SelSrc::Fixed { bank: Bank::Special, reg: SR_XY_P[k], mods: Mods::default() }), None, None],
    };
    let coord = |k: usize| Some(SelSrc::Virtual { v: xy[k], mods: Mods::default() });
    let fetch = SelGroup {
        op: SelOp::Sample {
            binding,
            proj: false,
            lod: SmpLod::Implicit,
            fetch: true,
            offset: None,
            cube: false,
            layer: false,
            gather: false,
            ms: false,
        },
        srcs: [coord(0), coord(1), None],
        ..sel.groups[at]
    };
    let groups = a.alloc_filled(after.len() + 3, fetch).map_err(|_| ChainError::OutOfScratch)?;
    groups[0] = read(0);
    groups[1] = read(1);
    groups[3..].copy_from_slice(after);
    Ok(Selected { groups, vregs: sel.vregs + 2, ..sel })
}

/// Compile `src` (fbload.frag) to the short load. Every intermediate lives
/// in `scratch`; the code goes to the keep arena as a compile's does, so the
/// caller holds a keep transaction (`store::begin_keep`).
pub fn build_fb_load(scratch: &Arena<'_>, src: &str) -> Result<ShcShader, ChainError> {
    let src = scratch.alloc_str(src).map_err(|_| ChainError::OutOfScratch)?;
    let l = crate::shaderc::online::lower::compile_to_ir(scratch, crate::shaderc::online::sema::Stage::Fragment, src)
        .map_err(|_| ChainError::Build(super::assemble::BuildError::Unsupported("the frame load's source")))?;
    chain::compile_fragment_rewritten(&l.module, &l.reflection, scratch, own_texel_fetch)
}
