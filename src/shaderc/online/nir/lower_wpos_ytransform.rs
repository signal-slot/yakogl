// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2015 Red Hat
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_wpos_ytransform.c
// Upstream: Mesa 26.2.1 src/mesa/state_tracker/st_glsl_to_nir.cpp (st_nir_lower_wpos_ytransform)
// Upstream-Copyright: Copyright (C) 2015 Red Hat (nir_lower_wpos_ytransform.c)
// Upstream-Copyright: Copyright (C) 2015 Red Hat (st_glsl_to_nir.cpp)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! `st_nir_lower_wpos_ytransform` (st_glsl_to_nir.cpp:391-436), called by
//! `st_link_glsl_to_nir` (:554) before `nir_lower_system_values`: on a
//! fragment shader, `nir_lower_wpos_ytransform` (nir_lower_wpos_ytransform.c)
//! with panfrost's caps, then `nir_lower_pntc_ytransform`.
//!
//! GL's window origin is the lower left corner and its pixel centres are at
//! half integers; panfrost on arch 6 and later takes the upper left corner
//! and integer centres (pan_screen.c:810-816). So each load of
//! gl_FragCoord gets 0.5 added to x and y, and y flipped by the state
//! uniform `gl_FbWposYTransform` (STATE_FB_WPOS_Y_TRANSFORM):
//! `y * t.x + t.y`. A `ddy`'s source is multiplied by `t.x`.
//!
//! The uniform is a new variable at the end of the shader's list, as
//! `nir_state_variable_create` (nir.c:432-444) makes it, loaded once at the
//! start of the shader. `_mesa_add_state_reference` puts it in the
//! program's parameter list after the uniforms, at the next vec4
//! (prog_parameter.c:282-283): [`super::io_link::lower_uniforms`] gives it
//! that place ([`is_state_var`]).
//!
//! `nir_lower_pntc_ytransform` returns at once on panfrost: its
//! `lower_wpos_pntc` option is not set (nir_lower_pntc_ytransform.c:116-117).
//!
//! Refused by name, before the shader changes: gl_SamplePosition
//! (`lower_load_sample_pos` is not ported; GLSL ES 1.00 has no such
//! value), a `load_frag_coord` (it appears only after
//! `nir_lower_system_values`), and a y bias that depends on the flip
//! (`adjY[0] != adjY[1]`, :87-98: a shader with
//! `layout(pixel_center_integer)`, which GLSL ES does not have).
//! `interp_deref_at_offset`, `load_barycentric_at_offset`,
//! `load_sample_pos`, `load_frag_coord_xy`, `ddy_fine` and `ddy_coarse`
//! are not in snir's intrinsic table, so no shader has them.

use super::io_vs::{imm_float_n, slot};
use super::lower_system_values::{SYSTEM_VALUE_FRAG_COORD, SYSTEM_VALUE_FRAG_COORD_XY, SYSTEM_VALUE_SAMPLE_POS};
use super::nir_builder::{channel, intrinsics_pass, load_var, vec};
use super::{
    metadata, mode, BaseType, BlockId, Builder, Cursor, DefId, InstrId, Kind, NirIndex, NirIntrinsic, NirOp, PassError,
    Shader, Stage, Type, Var, VarId,
};

const PASS: &str = "st_nir_lower_wpos_ytransform";

type R<T> = Result<T, PassError>;

/// The name `get_transform` gives the state uniform
/// (nir_lower_wpos_ytransform.c:47-50).
pub const WPOS_TRANSFORM_NAME: &str = "gl_FbWposYTransform";

/// Whether a uniform is a state variable (`var->state_slots`): one the
/// state tracker's passes made, named "gl_..." (nir_lower_wpos_ytransform.c:44-46:
/// "name must be prefixed w/ gl_ to trigger slot based special handling").
/// A user uniform cannot have that prefix (GLSL ES 1.00 section 3.8); the
/// built-in structure gl_DepthRange is one too (its `state_slots`), which
/// Panfrost's state tracker leaves a structure (from_ir/struct_uniforms.rs
/// `DEPTH_RANGE`).
pub fn is_state_var(v: &Var) -> bool {
    v.mode == mode::UNIFORM && v.name.starts_with("gl_")
}

/// The caps `st_nir_lower_wpos_ytransform` copies into
/// `nir_lower_wpos_ytransform_options` (st_glsl_to_nir.cpp:409-416).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options {
    pub fs_coord_origin_upper_left: bool,
    pub fs_coord_origin_lower_left: bool,
    pub fs_coord_pixel_center_integer: bool,
    pub fs_coord_pixel_center_half_integer: bool,
}

impl Options {
    /// Panfrost's caps (pan_screen.c:810-816) for `arch`.
    pub fn panfrost(arch: u32) -> Options {
        Options {
            fs_coord_origin_upper_left: true,
            fs_coord_origin_lower_left: false,
            fs_coord_pixel_center_integer: arch >= 6,
            fs_coord_pixel_center_half_integer: arch < 6,
        }
    }
}

/// The two `shader_info.fs` fields the pass reads. GLSL ES has neither
/// `layout(origin_upper_left)` nor `layout(pixel_center_integer)`
/// (ARB_fragment_coord_conventions), so both are false for every shader
/// snir takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct FsCoordInfo {
    pub origin_upper_left: bool,
    pub pixel_center_integer: bool,
}

/// `st_nir_lower_wpos_ytransform` (st_glsl_to_nir.cpp:391-436): nothing on
/// a vertex shader; on a fragment shader [`nir_lower_wpos_ytransform`]
/// (and `nir_lower_pntc_ytransform`, nothing on panfrost).
pub fn st_nir_lower_wpos_ytransform(sh: &mut Shader, options: &Options, info: FsCoordInfo) -> R<bool> {
    if sh.stage != Stage::Fragment {
        return Ok(false);
    }
    nir_lower_wpos_ytransform(sh, options, info)
}

/// What [`lower_wpos_ytransform_instr`] does with an intrinsic.
enum Action {
    FragCoord,
    Ddy,
    None,
}

/// The intrinsic's action (nir_lower_wpos_ytransform.c:277-313), or the
/// refusal of a case not ported.
fn action(sh: &Shader, i: InstrId) -> R<Action> {
    let Kind::Intrinsic { op, .. } = sh.instr(i).kind else { return Ok(Action::None) };
    match op {
        NirIntrinsic::LoadDeref => {
            let d = sh.def_instr(sh.src_def(sh.instr_src(i, 0)));
            let Kind::Deref(dr) = sh.instr(d).kind else { return Ok(Action::None) };
            let var = sh.var(dr.var);
            if var.mode != mode::SYSTEM_VALUE {
                return Ok(Action::None);
            }
            match var.location {
                SYSTEM_VALUE_FRAG_COORD | SYSTEM_VALUE_FRAG_COORD_XY => Ok(Action::FragCoord),
                SYSTEM_VALUE_SAMPLE_POS => {
                    Err(PassError::Refused { pass: PASS, shape: "a load of gl_SamplePosition (not ported)" })
                }
                _ => Ok(Action::None),
            }
        }
        NirIntrinsic::LoadInterpolatedInput if sh.io_semantics(i).unwrap_or_default().location == slot::POS => {
            Ok(Action::FragCoord)
        }
        NirIntrinsic::LoadFragCoord => Err(PassError::Refused {
            pass: PASS,
            shape: "a load_frag_coord (made only by nir_lower_system_values, which runs after)",
        }),
        NirIntrinsic::Ddy => Ok(Action::Ddy),
        _ => Ok(Action::None),
    }
}

/// `nir_lower_wpos_ytransform` (nir_lower_wpos_ytransform.c:316-332):
/// `nir_shader_intrinsics_pass` with [`lower_wpos_ytransform_instr`],
/// keeping the control flow metadata.
pub fn nir_lower_wpos_ytransform(sh: &mut Shader, options: &Options, info: FsCoordInfo) -> R<bool> {
    /* the refusals first, so a refused shader stays as it was */
    let adj = adjustment(options, info)?;
    let mut block: BlockId = sh.start_block();
    while !block.is_none() {
        for i in sh.block_instrs(block) {
            action(sh, i)?;
        }
        block = sh.block_cf_tree_next(block);
    }

    let mut transform: Option<DefId> = None;
    intrinsics_pass(sh, metadata::CONTROL_FLOW, &mut |sh, i| match action(sh, i)? {
        Action::FragCoord => emit_wpos_adjustment(sh, &mut transform, i, adj),
        Action::Ddy => lower_ddy(sh, &mut transform, i),
        Action::None => Ok(false),
    })
}

/// What `lower_fragcoord` (nir_lower_wpos_ytransform.c:120-207) decides
/// from the options and the shader's conventions: the flip, and the x and
/// y biases.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Adjustment {
    invert: bool,
    adj_x: f32,
    adj_y: [f32; 2],
}

/// The decisions of `lower_fragcoord` (:159-204); `UNREACHABLE("invalid
/// options")` and the flip-dependent y bias are refused.
fn adjustment(options: &Options, info: FsCoordInfo) -> R<Adjustment> {
    let invalid = Err(PassError::Refused { pass: PASS, shape: "invalid options" });
    let mut adj = Adjustment { invert: false, adj_x: 0.0, adj_y: [0.0, 0.0] };
    if info.origin_upper_left {
        /* Fragment shader wants origin in upper-left */
        if options.fs_coord_origin_upper_left {
            /* the driver supports upper-left origin */
        } else if options.fs_coord_origin_lower_left {
            adj.invert = true;
        } else {
            return invalid;
        }
    } else {
        /* Fragment shader wants origin in lower-left */
        if options.fs_coord_origin_lower_left {
            /* the driver supports lower-left origin */
        } else if options.fs_coord_origin_upper_left {
            adj.invert = true;
        } else {
            return invalid;
        }
    }
    if info.pixel_center_integer {
        if options.fs_coord_pixel_center_integer {
            adj.adj_y[1] = 1.0;
        } else if options.fs_coord_pixel_center_half_integer {
            adj.adj_x = -0.5;
            adj.adj_y = [-0.5, 0.5];
        } else {
            return invalid;
        }
    } else if options.fs_coord_pixel_center_half_integer {
        /* the driver supports pixel center half integer */
    } else if options.fs_coord_pixel_center_integer {
        adj.adj_x = 0.5;
        adj.adj_y = [0.5, 0.5];
    } else {
        return invalid;
    }
    if adj.adj_y[0] != adj.adj_y[1] {
        /* :87-98 builds nir_bcsel(cond, imm(adjY[0]), imm(adjY[1])), whose
         * argument order the C compiler chooses; no reference checks it */
        return Err(PassError::Refused {
            pass: PASS,
            shape: "a y bias that depends on the flip (layout(pixel_center_integer))",
        });
    }
    Ok(adj)
}

/// `get_transform` (nir_lower_wpos_ytransform.c:40-57): the first call
/// makes the state uniform `gl_FbWposYTransform` (a vec4, no precision,
/// at the end of the variable list) and loads it at the start of the
/// shader; later calls give that load.
fn get_transform(sh: &mut Shader, transform: &mut Option<DefId>) -> R<DefId> {
    if let Some(t) = *transform {
        return Ok(t);
    }
    let var: VarId = sh.var_create(Var {
        mode: mode::UNIFORM,
        ty: Type::vec(BaseType::Float, 4),
        precision: 0,
        location: 0,
        location_frac: 0,
        interpolation: 0,
        centroid: false,
        driver_location: 0,
        name: WPOS_TRANSFORM_NAME,
    })?;
    let at = sh.before_impl();
    let mut b = Builder::at(sh, at);
    let t = load_var(&mut b, var)?;
    *transform = Some(t);
    Ok(t)
}

/// `nir_fadd_imm` (nir_builder.h): `x + y` with the constant at `x`'s bit
/// size, the constant first.
fn fadd_imm(b: &mut Builder, x: DefId, y: f32) -> R<DefId> {
    let bits = b.sh.def(x).bits;
    let c = imm_float_n(b, y, bits)?;
    Ok(b.alu(NirOp::Fadd, &[x.into(), c.into()])?)
}

/// `emit_wpos_adjustment` (nir_lower_wpos_ytransform.c:59-118).
fn emit_wpos_adjustment(sh: &mut Shader, transform: &mut Option<DefId>, intr: InstrId, adj: Adjustment) -> R<bool> {
    let mut c = 0usize;
    if let Some(component) = sh.index(intr, NirIndex::Component) {
        c = component as usize;
        /* this pass only alters the first two components */
        if c > 1 {
            return Ok(false);
        }
    }
    let Kind::Intrinsic { num_components, .. } = sh.instr(intr).kind else { return Ok(false) };
    let n = num_components as usize;
    if c + n > 4 {
        /* wpos[4] (:79) cannot hold it */
        return Err(PassError::Refused { pass: PASS, shape: "a load past the fourth component" });
    }
    if c == 0 && n == 1 && adj.adj_x == 0.0 {
        return Ok(false);
    }

    let wpostrans = get_transform(sh, transform)?;

    let def = sh.instr(intr).def;
    let mut b = Builder::at(sh, Cursor::AfterInstr(intr));
    let mut wpos: [Option<DefId>; 4] = [None; 4];
    for i in 0..n {
        wpos[i + c] = Some(channel(&mut b, def, i as u8)?);
    }

    /* First, apply the coordinate shift: */
    if let Some(x) = wpos[0].filter(|_| adj.adj_x != 0.0) {
        wpos[0] = Some(fadd_imm(&mut b, x, adj.adj_x)?);
    }
    /* adjY[0] != adjY[1] is refused in adjustment() */
    if let Some(y) = wpos[1].filter(|_| adj.adj_y[0] != 0.0) {
        wpos[1] = Some(fadd_imm(&mut b, y, adj.adj_y[0])?);
    }

    if let Some(y) = wpos[1] {
        /* Now the conditional y flip: STATE_FB_WPOS_Y_TRANSFORM.xy/zw will
         * be inversion/identity, or the other way around if we're drawing
         * to an FBO. wpos.y = wpos.y * trans.x/z + trans.y/w. The build
         * evaluates the call's arguments right to left: the channel
         * base + 1 comes first (the reference's print). */
        let base = if adj.invert { 0 } else { 2 };
        let add = channel(&mut b, wpostrans, base + 1)?;
        let mul = channel(&mut b, wpostrans, base)?;
        wpos[1] = Some(b.alu(NirOp::FfmaWeak, &[y.into(), mul.into(), add.into()])?);
    }

    let mut comps = [def; 4];
    for (k, d) in wpos[c..c + n].iter().enumerate() {
        /* every component from c to c + n - 1 was set above */
        comps[k] = d.ok_or(PassError::Refused { pass: PASS, shape: "a component of the load not set" })?;
    }
    let new_wpos = vec(&mut b, &comps[..n])?;
    b.sh.def_rewrite_uses_after(def, new_wpos);
    Ok(true)
}

/// `lower_ddy` (nir_lower_wpos_ytransform.c:209-225): `ddy(p)` becomes
/// `ddy(p * f2fN(trans.x))` (`nir_f2fN` is the channel itself at 32
/// bits).
fn lower_ddy(sh: &mut Shader, transform: &mut Option<DefId>, ddy: InstrId) -> R<bool> {
    let wpostrans = get_transform(sh, transform)?;
    let s = sh.instr_src(ddy, 0);
    let p = sh.src_def(s);
    let bits = sh.def(p).bits;
    let mut b = Builder::at(sh, Cursor::BeforeInstr(ddy));
    let mut trans = channel(&mut b, wpostrans, 0)?;
    trans = match bits {
        32 => trans,
        16 => b.alu(NirOp::F2f16, &[trans.into()])?,
        _ => return Err(PassError::Refused { pass: PASS, shape: "a ddy of a size other than 16 or 32 bits" }),
    };
    let pt = b.alu(NirOp::Fmul, &[p.into(), trans.into()])?;
    sh.src_rewrite(s, pt);
    Ok(true)
}
