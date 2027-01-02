// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The texture look-ups (S14, item H of #11251): GLSL ES 1.00's
//! `texture2D`, `texture2DProj` (vec3 and vec4), `texture2DLod`,
//! `texture2DProjLod`, `textureCube`, `textureCubeLod` and the bias forms,
//! and ES 3.00's `texture`, `textureProj`, `textureLod` and
//! `textureProjLod`, their `Offset`, `Grad` and `GradOffset` forms,
//! `texelFetch`, `texelFetchOffset` and `textureSize`, of every sampler
//! type of the two languages, as Mesa 26.2.1 has them at the translation's
//! point (paths under `src/compiler/glsl/`):
//!
//! - The built-in's body is one `ir_texture` of its parameters
//!   (builtin_functions.cpp `_texture`, :7820-7930): the coordinate is `P`
//!   whole, or, for a projective form, `P.xy` (`swizzle_for_size`, :7845)
//!   and the projector `P`'s last lane (:7849-7850); the level (`ir_txl`,
//!   :7868-7871) or the bias (`ir_txb`, :7926-7929) is a parameter of its
//!   own. A vertex shader's `texture2D` is `ir_tex` too (no level).
//! - A coordinate wider than the sampler's (`glsl_get_sampler_coordinate_
//!   components`: a layer counts) is read through a swizzle, and a shadow
//!   sampler's comparator is `P`'s lane 2, or 3 behind a coordinate of
//!   three (:7852-7866); the gradients, the offset and, after the offset,
//!   the bias are parameters of their own (:7872-7889, :7926). `texelFetch`
//!   reads its int `P` and level whole (`_texelFetch`, :8001-8055);
//!   `textureSize` has a level alone (`_textureSize`, :7756-7780).
//! - A built-in's parameter is replaced by a copy of the argument's
//!   expression at each read (opt_function_inlining.cpp:102-125, :229-247):
//!   a projective form makes `P`'s expression twice, once for the
//!   coordinate and once for the projector ([`Tx::remake`]).
//! - glsl_to_nir's `visit(ir_texture *)` (glsl_to_nir.cpp:2631-2810): the
//!   sampler's deref first (`evaluate_deref`, :2731), then the coordinate,
//!   the projector, the comparator, the offset, then the bias, level or
//!   gradients, each `evaluate_rvalue` in that order; a `nir_tex_instr` of
//!   op `tex`, `txb`, `txl`, `txd`, `txf` or `txs`, the sampler's dimension,
//!   layers and comparison, `dest_type` the result's type (a `vec4`, a
//!   shadow look-up's `float`: `is_new_style_shadow`, :2718-2724) and
//!   `coord_components` the coordinate's lanes (:2740).
//! - `gl_nir_inline_functions` (gl_nir_linker.c:160-198) removes the
//!   `deref_texture_src` intrinsic glsl_to_nir puts between the deref and
//!   the look-up: sources 0 and 1 become the texture and the sampler deref,
//!   both the deref itself, and `can_speculate` is set.
//!
//! The sampler is a uniform variable of its sampler type, declared at its
//! first look-up, of its declared word: a look-up of a mediump or lowp
//! sampler is a 16-bit one (lower_precision.cpp:384-394, `float16` its
//! `dest_type`), whose value the front end's precision table calls
//! mediump; each argument is a tree of its own, read at 32 bits (a
//! lowered root through `f2f32`, from_ir/precision.rs). An integer
//! sampler's look-up is 32-bit whatever the sampler's word: panfrost has
//! no `int16` (`can_lower_type`). An
//! element of an array of samplers is a `deref_array` whose index, an int
//! `const_temp`, is read before the array's deref (glsl_to_nir.cpp
//! :2916-2929; [`Tx::index`]).
//!
//! A sampler in a structure (`u.m`, `u[1].m`, `u.s.a[2].m`) is the
//! variable `gl_nir_lower_samplers_as_deref` splits out of the structure
//! (gl_nir_lower_samplers_as_deref.c:144-230), made here at once
//! ([`Tx::struct_samplers`], lower_samplers.rs): `lower@<path>`, an array
//! over the structure array around it, and the deref chain without the
//! structure's member derefs. The descriptor index of each is Mesa's,
//! the structure's samplers numbered together, field by field, its
//! unread ones too (lower_samplers.rs `opaque_indices`). An array of
//! structures is the translation's variable beside them, which the link
//! resizes as Mesa's (link_uniforms.rs) before its samplers are numbered.
//! A member inside nested arrays (`u.m[1].s[2].t`, `u.m[1].t[2]`), an
//! array of arrays in Mesa, is one array here ([`member_of`]).
//!
//! The IR keeps only the look-up's `Op::Tex`; the origin table names the
//! built-in and its value arguments, from which the look-up is built here
//! ([`look_ups`]); the front end's own projective divide of a projective
//! form with a level or a bias (builtin_call.rs `texture`) is its
//! expansion (`Origin::Step`), not made.
//!
//! A stage may read uniforms of the block beside its look-ups. The IR lists
//! the samplers after the block's uniforms, so where Mesa declares a
//! sampler among them is lost (#25284, item J1): the sampler's variable is
//! declared at the stage's first look-up, after the block's ([`Tx::declare_samplers`]).
//! No word depends on that place. The parameter list takes no opaque
//! uniform (`add_parameter`, gl_nir_link_uniforms.c:745-747), so each
//! block uniform's dword is the same wherever a sampler is declared
//! (io_link.rs `lower_uniforms`); a sampler's `driver_location` and its
//! `opaque` index count the samplers alone (st_nir_assign_uniform_locations
//! st_glsl_to_nir.cpp:144-150, lower_samplers.rs `opaque_indices`); and
//! the NIR the comparison reads drops the `decl_var` lines. The order of the
//! samplers among themselves does change the indices (`opaque_indices`
//! numbers the variables in list order, as `get_next_index` numbers
//! Mesa's in declaration order), so at the stage's first look-up every
//! sampler its look-ups name is declared, in the order of the
//! declarations ([`Tx::declare_samplers`]), whichever is looked up first.
//!
//! An argument that is a constant expression is its constant
//! (`process_parameters`, ast_function.cpp:60-64), folded by
//! glsl_const::fold before the translation. A projective coordinate's
//! GLSL width is the one the front end recorded for the call
//! (`Origin::Builtin`'s `width`): the IR's read of a vec3 `P.xyz` is
//! `P.xyzz`, the same as a vec4 `P.xyzz` ([`projective_width`]).
//!
//! Refused by name: an argument of constants that was not folded (a
//! module glsl_const::fold did not see), a look-up inside a look-up's
//! argument. A matrix product inside an argument is flattened ahead of the
//! statement (`ir_rvalue_visitor` leaves an `ir_texture`'s operands as an
//! expression's), as one inside a built-in's is.

/* the parent's imports and items, as the other files of the translation */
use super::*;

use super::super::lower_samplers;
use super::super::{AluType, SampledType, SamplerDim, SamplerType, Tex, TexOp, TexSrcType};
use super::call::constant_expr;
use super::int_bool::{int_or_bool, is_konst};
use crate::shaderc::online::ir::{ScalarType, TexDim, TexLod};
use crate::shaderc::online::lodkey::{MAGNIFY_LOD, MAG_SWITCH_C};
use crate::shaderc::SHC_UNIFORM_NO_BLOCK;

/// The built-ins this file builds.
pub(super) const LOOK_UPS: &[&str] = &[
    "texture2D",
    "texture2DProj",
    "texture2DLod",
    "texture2DProjLod",
    "textureCube",
    "textureCubeLod",
    "texture",
    "textureProj",
    "textureLod",
    "textureProjLod",
    "textureOffset",
    "textureProjOffset",
    "textureLodOffset",
    "textureProjLodOffset",
    "textureGrad",
    "textureGradOffset",
    "textureProjGrad",
    "textureProjGradOffset",
    "texelFetch",
    "texelFetchOffset",
    "textureSize",
];

/// The NIR sampler type of the uniform type `gl_type` (`GL_SAMPLER_2D`,
/// ..., GLES3/gl3.h), or None for a type that is no sampler of GLSL ES
/// 1.00 or 3.00.
pub(super) fn sampler_type(gl_type: u16) -> Option<SamplerType> {
    use SampledType::{Float, Int, Uint};
    use SamplerDim::{Cube, D2, D3};
    let (dim, array, shadow, sampled) = match gl_type {
        0x8B5E => (D2, false, false, Float),
        0x8B5F => (D3, false, false, Float),
        0x8B60 => (Cube, false, false, Float),
        0x8B62 => (D2, false, true, Float),
        0x8DC1 => (D2, true, false, Float),
        0x8DC4 => (D2, true, true, Float),
        0x8DC5 => (Cube, false, true, Float),
        0x8DCA => (D2, false, false, Int),
        0x8DCB => (D3, false, false, Int),
        0x8DCC => (Cube, false, false, Int),
        0x8DCF => (D2, true, false, Int),
        0x8DD2 => (D2, false, false, Uint),
        0x8DD3 => (D3, false, false, Uint),
        0x8DD4 => (Cube, false, false, Uint),
        0x8DD7 => (D2, true, false, Uint),
        _ => return None,
    };
    Some(SamplerType { dim, array, shadow, sampled })
}

/// [`sampler_type`] of a declaration in a sampler's row.
fn declared_type(gl_type: u16) -> Result<SamplerType, PassError> {
    sampler_type(gl_type).ok_or(shape("a sampler's row of a type that is no sampler of GLSL ES"))
}

/// `glsl_get_sampler_coordinate_components` (glsl_types.c): the lanes of a
/// look-up's coordinate, a layer among them.
fn coord_size(ty: SamplerType) -> u8 {
    let dim = if ty.dim == SamplerDim::D2 { 2 } else { 3 };
    dim + u8::from(ty.array)
}

/// One look-up the translation builds ([`look_ups`]).
#[derive(Clone, Copy, Debug)]
pub(super) struct LookUp {
    /// The `Op::Tex` value.
    pub(super) r: u32,
    op: TexOp,
    /// The sampler's type.
    ty: SamplerType,
    /// The sampler's declaration in `Module::uniforms`, and the element of
    /// an array of samplers.
    uniform: u16,
    elem: Option<u8>,
    /// The value arguments in `Module::origin_args`: the coordinate (but
    /// for a `txs`), the level or the two gradients, the offset, the bias.
    pub(super) args: (u32, u8),
    /// `P`'s GLSL width (0 for a `txs`, which has none).
    width: u8,
    proj: bool,
    offset: bool,
}

impl LookUp {
    /// The argument that is the offset, when the form has one: after the
    /// level or the gradients, before the bias (builtin_functions.cpp
    /// :7881-7889, :7923-7930).
    fn offset_arg(&self) -> Option<usize> {
        self.offset.then_some(match self.op {
            TexOp::Txl | TexOp::Txf => 2,
            TexOp::Txd => 3,
            _ => 1,
        })
    }

    /// The look-up compares with a lane of `P`.
    fn compares(&self) -> bool {
        self.op != TexOp::Txs && self.ty.shadow
    }

    /// The body reads `P` twice: for the coordinate, and for the projector or
    /// the comparator. A call in it stays a statement (do_tree_grafting).
    pub(super) fn reads_twice(&self) -> bool {
        self.proj || self.compares()
    }

    /// The first argument that is the level, the bias or the gradients.
    fn level_arg(&self) -> usize {
        match self.op {
            TexOp::Txs => 0,
            TexOp::Txb => 1 + usize::from(self.offset),
            _ => 1,
        }
    }
}

/// The form a built-in's name and its `n` value arguments have: the op, and
/// whether it projects and has an offset (builtin_functions.cpp's `_texture`,
/// `_texelFetch` and `_textureSize` of each name).
fn form(name: &str, n: usize) -> Option<(TexOp, bool, bool)> {
    let proj = name.contains("Proj");
    let offset = name.ends_with("Offset");
    let after = n.checked_sub(1 + usize::from(offset));
    let op = match name {
        "textureSize" if n == 1 => TexOp::Txs,
        _ if name.starts_with("texelFetch") => (after? == 1).then_some(TexOp::Txf)?,
        _ if name.contains("Grad") => (after? == 2).then_some(TexOp::Txd)?,
        _ if name.contains("Lod") => (after? == 1).then_some(TexOp::Txl)?,
        _ => match after? {
            0 => TexOp::Tex,
            1 => TexOp::Txb,
            _ => return None,
        },
    };
    Some((op, proj, offset))
}

/// The look-ups of `m`, planned: each one's form from its built-in and
/// arguments, the front end's expansion of it marked [`Chain::Step`]
/// (never made), its arguments' values [`Chain::Arg`] (made where the
/// look-up reads them, [`Tx::look_up`]), and `uses` as GLSL has them: an
/// argument read once by each copy. After [`calls`], whose bodies a
/// look-up's argument may hold.
pub(super) fn look_ups<'a>(
    m: &Module<'_>,
    uses: &mut [u16],
    chain: &mut [Chain],
    calls: &[Call],
    arena: &Arena<'a>,
    out: &mut AVec<'a, LookUp>,
) -> Result<(), PassError> {
    let is_const = |v: ValueId| is_konst(m, v);
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        /* (the unit, the IR's dimension, comparison and result, whether the
         * op itself projects, its level) */
        let (sampler, want, op_proj, lod, op_offset) = match m.instrs[i] {
            Op::Tex { dim, shadow, proj, ret, sampler, lod, offset, .. } => {
                (sampler, (dim, Some((shadow, ret))), proj, lod, offset.is_some())
            }
            Op::TexSize { sampler, dim, lod } => (sampler, (dim, None), false, TexLod::Fetch(lod), false),
            _ => continue,
        };
        /* a look-up nothing reads is dropped (statements.rs) */
        if chain[i] == Chain::Dead {
            continue;
        }
        let Some(Origin::Builtin { id, args, width: p_width, .. }) = m.origin_of(v) else {
            return Err(shape("a look-up the origin table does not name"));
        };
        let name = builtin_call::builtin_name(id).unwrap_or("");
        let srcs = m.origin_args_of(args);
        let built = LOOK_UPS.contains(&name) && matches!(m.instrs[i], Op::TexSize { .. }) == (name == "textureSize");
        let Some((op, proj, offset)) = form(name, srcs.len()).filter(|_| built) else {
            return Err(shape("a look-up whose built-in and arguments the translation does not build"));
        };
        let (uniform, elem, ty) = sampler_of(m, sampler, want)?;
        let mut l = LookUp { r: i as u32, op, ty, uniform, elem, args, width: 0, proj, offset };
        /* the IR's form of it (builtin_call.rs `texture`, `texture_es3`):
         * a vertex shader's look-up with no level reads level 0.0, which
         * GLSL does not have; an offset is in the op itself */
        let level = srcs.get(l.level_arg()).map(|a| a.val);
        let same = match (op, lod) {
            (TexOp::Tex, TexLod::Implicit) => m.stage == SHC_STAGE_FRAGMENT,
            (TexOp::Tex, TexLod::Lod(z)) => m.stage != SHC_STAGE_FRAGMENT && is_const(z.val),
            (TexOp::Txb, TexLod::Bias(x)) | (TexOp::Txl, TexLod::Lod(x)) => level == Some(x.val),
            (TexOp::Txf | TexOp::Txs, TexLod::Fetch(x)) => level == Some(x.val),
            /* the front end's copy of a swizzled gradient is a step of the
             * expansion, walked below */
            (TexOp::Txd, TexLod::Grad { .. }) => true,
            _ => false,
        };
        if !same || op_offset != offset {
            return Err(shape("a look-up whose level or offset in the IR is not its built-in's"));
        }
        /* the front end's expansion between the arguments and the look-up
         * (the projective divide of builtin_call.rs `texture`): its
         * reads are gone, its values never made */
        let mut steps = [0u32; 8];
        let mut n = 0;
        let mut stack = [ValueId(0); 16];
        let mut sp = 0;
        m.instrs[i].for_each_src(|s| {
            if sp < stack.len() {
                stack[sp] = s.val;
                sp += 1;
            }
            if let Some(u) = uses.get_mut(s.val.0 as usize) {
                *u = u.saturating_sub(1);
            }
        });
        while sp > 0 {
            sp -= 1;
            let w = stack[sp];
            if srcs.iter().any(|a| a.val == w) || is_const(w) || steps[..n].contains(&w.0) {
                continue;
            }
            /* a swizzled gradient's copy: a slot stored once and loaded
             * back (lower.rs `identity`), both steps */
            if let (Some(Origin::Step), Some(&Op::LoadLocal { local, index: None, .. })) = (m.origin_of(w), m.def(w)) {
                let st = (0..m.instrs.len()).find(|&k| {
                    m.origin_of(ValueId(k as u32)) == Some(Origin::Step)
                        && matches!(m.instrs[k], Op::StoreLocal { local: l, index: None, .. } if l == local)
                });
                let Some((st, &Op::StoreLocal { src, .. })) = st.map(|k| (k, &m.instrs[k])) else {
                    return Err(shape("a gradient's copy without its store"));
                };
                if n + 2 > steps.len() || sp == stack.len() {
                    return Err(shape("a look-up's expansion of more than 8 values"));
                }
                steps[n] = w.0;
                n += 1;
                if let Some(u) = uses.get_mut(src.val.0 as usize) {
                    *u = u.saturating_sub(1);
                }
                chain[st] = Chain::Step;
                stack[sp] = src.val;
                sp += 1;
                continue;
            }
            let (Some(Origin::Step), Some(&Op::Alu(a, s))) = (m.origin_of(w), m.def(w)) else {
                return Err(shape("a look-up that reads a value other than its arguments"));
            };
            if n == steps.len() || sp + 3 > stack.len() {
                return Err(shape("a look-up's expansion of more than 8 values"));
            }
            steps[n] = w.0;
            n += 1;
            for x in &s[..a.arity()] {
                if let Some(u) = uses.get_mut(x.val.0 as usize) {
                    *u = u.saturating_sub(1);
                }
                stack[sp] = x.val;
                sp += 1;
            }
        }
        for &w in &steps[..n] {
            if uses[w as usize] != 0 {
                return Err(shape("a value of a look-up's expansion read outside the look-up"));
            }
            chain[w as usize] = Chain::Step;
        }
        l.width = match m.instrs[i] {
            Op::Tex { coord, .. } if proj => projective_width(m, &m.instrs[i], op_proj, coord, srcs[0], p_width)?,
            Op::Tex { .. } if ty.shadow => coord_size(ty).max(2) + 1,
            Op::Tex { .. } => coord_size(ty),
            _ => 0,
        };
        match uses[i] {
            0 => return Err(shape("a look-up nothing reads (GLSL's dead code removal drops it)")),
            1 => {}
            /* the vector of `m * v`, read by the term of each column: one
             * `mat_op_to_vec` assignment holds the look-up
             * (matrix.rs `mat_vec_chains`) */
            n if matrix_terms(m, v) == n => {}
            /* that of `v * m`, read by each column's dot product */
            n if super::alu::dot_vector(m, v, n) => {}
            _ => return Err(shape("a look-up read for several users (the front end shares it)")),
        }
        /* each copy of an argument reads it once (a value passed twice is
         * one); GLSL folds an argument of constants (ast_function.cpp
         * :60-64), which glsl_const::fold has done before */
        for (k, a) in srcs.iter().enumerate() {
            if is_const(a.val) || srcs[..k].iter().any(|b| b.val == a.val) {
                continue;
            }
            if constant_expr(m, a.val, 0) {
                return Err(shape(
                    "a look-up's argument of constants other than a literal (glsl_const::fold did not run)",
                ));
            }
            if uses[a.val.0 as usize] != 0 {
                return Err(shape("an argument of a look-up read outside the look-up"));
            }
            uses[a.val.0 as usize] = 1;
            mark(m, uses, chain, calls, a.val, i as u32, k as u8)?;
        }
        out.push(arena, l).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    }
    Ok(())
}

/// How many terms of the front end's `m * v` products (`Origin::MatVec`)
/// read `v` as the vector.
fn matrix_terms(m: &Module<'_>, v: ValueId) -> u16 {
    let term = |(k, op): &(usize, &Op)| {
        matches!(**op, Op::Alu(AluOp::Fmul | AluOp::Ffma, [_, x, _]) if x.val == v)
            && m.origin_of(ValueId(*k as u32)) == Some(Origin::MatVec)
    };
    m.instrs.iter().enumerate().filter(term).count() as u16
}

/// The GLSL width of a projective look-up's `P`, 3 or 4: `width`, the
/// type checker's width of the argument as the front end recorded it
/// (`Origin::Builtin`). The argument's `Src` alone does not keep it: a
/// vec3 `P.xyz` is read as `P.xyzz` (builtin_call.rs `texture` repeats
/// its z into w), the same read as a vec4 `P.xyzz` (tests/mali_snir_projw.rs).
/// The lane the IR divides by, lane w of the coordinate the `Op::Tex`
/// reads (`proj`) or the lane of the front end's reciprocal (a projective
/// form with a level or a bias, written out), must be the argument's last
/// lane at that width.
fn projective_width(m: &Module<'_>, op: &Op, op_proj: bool, coord: Src, p: Src, width: u8) -> Result<u8, PassError> {
    let lost = || shape("a projective look-up that does not divide by its coordinate's last lane");
    let lane = if op_proj {
        if coord.val != p.val {
            return Err(shape("a projective look-up whose coordinate is not its argument"));
        }
        coord.swizzle[3]
    } else {
        /* fmul(P, frcp(P.last)) */
        let Op::Tex { coord, .. } = *op else { return Err(lost()) };
        let Some(&Op::Alu(AluOp::Fmul, [x, r, _])) = m.def(coord.val) else { return Err(lost()) };
        let Some(&Op::Alu(AluOp::Frcp, [d, ..])) = m.def(r.val) else { return Err(lost()) };
        if x.val != p.val || d.val != p.val {
            return Err(lost());
        }
        d.swizzle[0]
    };
    if !matches!(width, 3 | 4) {
        return Err(shape("a projective look-up whose coordinate's width the front end did not record"));
    }
    if p.swizzle[usize::from(width) - 1] != lane {
        return Err(lost());
    }
    Ok(width)
}

/// The declaration of the sampler at unit `unit` (lower.rs `operand`: an
/// array's element k at its binding + k), the element, and its type, which
/// is the look-up's: `want`, the IR's dimension and (but for a size query)
/// comparison and result.
fn sampler_of(
    m: &Module<'_>,
    unit: u8,
    want: (TexDim, Option<(bool, ScalarType)>),
) -> Result<(u16, Option<u8>, SamplerType), PassError> {
    let at = |u: &&crate::shaderc::online::ir::UniformDecl<'_>| {
        u.dword_off == SHC_UNIFORM_NO_BLOCK
            && (u32::from(u.binding)..u32::from(u.binding) + u32::from(u.array_len.max(1))).contains(&u32::from(unit))
    };
    let k = m.uniforms.iter().position(|u| at(&u)).ok_or(shape("a look-up of no declared sampler"))?;
    let d = m.uniforms[k];
    if d.inner > 1 {
        return Err(shape("a sampler in a structure"));
    }
    let ty = sampler_type(d.gl_type).ok_or(shape("a look-up of a uniform that is no sampler of GLSL ES"))?;
    let dim = match (ty.dim, ty.array) {
        (SamplerDim::D2, true) => TexDim::D2Array,
        (SamplerDim::D3, _) => TexDim::D3,
        (SamplerDim::Cube, _) => TexDim::Cube,
        _ => TexDim::D2,
    };
    let ret = match ty.sampled {
        SampledType::Float => ScalarType::F32,
        SampledType::Int => ScalarType::I32,
        SampledType::Uint => ScalarType::U32,
    };
    if want.0 != dim || want.1.is_some_and(|w| w != (ty.shadow, ret)) {
        return Err(shape("a look-up whose sampler's type is not its form's"));
    }
    if d.name.contains('.') {
        let s = member_of(m, k, unit)?;
        return Ok((s.rep, s.elem, ty));
    }
    let elem = (d.array_len > 1).then(|| unit - d.binding);
    Ok((k as u16, elem, ty))
}

/// The structure uniform a member row `name` is of: `u` of `u.m`, `u[1].m`.
fn root_of(name: &str) -> &str {
    name.find(['.', '[']).map_or(name, |i| &name[..i])
}

/// The front end's sampler rows of the structure uniform `root`.
fn struct_rows<'m, 'a>(
    m: &'m Module<'a>,
    root: &'m str,
) -> impl Iterator<Item = (usize, &'m crate::shaderc::online::ir::UniformDecl<'a>)> + 'm {
    m.uniforms
        .iter()
        .enumerate()
        .filter(move |(_, u)| u.dword_off == SHC_UNIFORM_NO_BLOCK && u.name.contains('.') && root_of(u.name) == root)
}

/// A sampler in a structure as `gl_nir_lower_samplers_as_deref` splits it
/// out ([`lower_samplers::SPLIT_PREFIX`]): the variable of the member's
/// path, an array over the structure arrays around the member or the
/// member's own array ([`lower_samplers::member_binding`]).
#[derive(Clone, Copy, Debug)]
struct Member {
    /// The first row of the path, which stands for the variable.
    rep: u16,
    /// The element of the variable, when it is an array.
    elem: Option<u8>,
    /// The variable's elements.
    total: u16,
}

/// Whether the structure uniform `root` holds a value of the uniform block
/// too (a row of it with a word).
fn holds_values(m: &Module<'_>, root: &str) -> bool {
    m.uniforms
        .iter()
        .any(|u| u.dword_off != SHC_UNIFORM_NO_BLOCK && u.name.len() > root.len() && root_of(u.name) == root)
}

/// Whether the stage reads a value of the block of the structure uniform
/// `root` (a `LoadUniform` of a word of one of its rows).
fn reads_values(m: &Module<'_>, root: &str) -> bool {
    m.instrs.iter().any(|op| {
        let &Op::LoadUniform { dword_off, .. } = op else { return false };
        m.uniforms.iter().any(|u| {
            u.dword_off != SHC_UNIFORM_NO_BLOCK
                && u.name.len() > root.len()
                && root_of(u.name) == root
                && (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1)))
                    .contains(&u32::from(dword_off))
        })
    })
}

/// The split variable of the sampler at `unit` of the member row `k`.
///
/// An array of structures is `update_array_sizes`'s to shrink: its
/// variable is the whole structure array (struct_uniforms.rs,
/// [`Tx::struct_samplers`]), which link_uniforms.rs resizes, and the split
/// variable with it, before lower_samplers.rs `opaque_indices` numbers the
/// samplers per element of the size left (`get_next_index`). The split
/// variable's elements are the front end's rows of the member, one per
/// structure, so element k is structure k's whatever the size.
///
/// A member inside nested arrays (an array of structures in an array of
/// structures, a sampler array in one) is an array of arrays in Mesa
/// (`remove_struct_derefs_prep`, gl_nir_lower_samplers_as_deref.c:94-101),
/// a deref of each level. A type here holds one level, so the variable is
/// one array of all the elements, the innermost array's running fastest:
/// the front end's rows are in that order, and it is the index
/// `lower_tex_src_to_offset` makes of the constant indices of the levels
/// (`base_index += index_in_array * array_elements`, nir_lower_samplers.c
/// :44-85), the same as `get_next_index` gave the element. An ES 1.00
/// sampler's index is a constant expression, so each index is one.
fn member_of(m: &Module<'_>, k: usize, unit: u8) -> Result<Member, PassError> {
    let d = m.uniforms[k];
    let root = root_of(d.name);
    let mut rep = None;
    let (mut elem, mut total) = (0usize, 0usize);
    for (j, u) in struct_rows(m, root).filter(|(_, u)| lower_samplers::same_member(u.name, d.name)) {
        let n = usize::from(u.array_len.max(1));
        rep.get_or_insert(j);
        if j == k {
            elem = total + usize::from(unit - u.binding);
        }
        total += n;
    }
    let rep = rep.ok_or(shape("a look-up of no declared sampler"))?;
    let total = u16::try_from(total).map_err(|_| shape("a structure's sampler array of more than 65535 elements"))?;
    let elem = if total > 1 {
        Some(u8::try_from(elem).map_err(|_| shape("a structure's sampler element past 255"))?)
    } else {
        None
    };
    Ok(Member { rep: rep as u16, elem, total })
}

/// Mark the values of argument `k` of the look-up `r`, from `v` down:
/// [`Chain::Arg`]. A call inside it keeps its own arguments (planned
/// before, [`calls`]); a value of it read elsewhere too is refused (GLSL's
/// argument is a tree, copied whole).
fn mark(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    calls: &[Call],
    v: ValueId,
    r: u32,
    k: u8,
) -> Result<(), PassError> {
    let mut stack = [ValueId(0); 64];
    stack[0] = v;
    let mut sp = 1;
    while sp > 0 {
        sp -= 1;
        let w = stack[sp];
        let i = w.0 as usize;
        if chain[i] != Chain::No {
            return Err(shape("a look-up's argument inside another construct (a call or a look-up)"));
        }
        match (m.def(w), m.origin_of(w)) {
            (Some(Op::Tex { .. } | Op::TexSize { .. }), _) => {
                return Err(shape("a look-up inside a look-up's argument"))
            }
            /* a matrix product: flattened ahead of the look-up's
             * statement, its flattening_tmp read here (matrix.rs
             * `mat_vec_chains`, glsl_ir.rs `defer_rhs`) */
            (_, Some(Origin::MatVec)) => {
                chain[i] = Chain::Arg { call: r, k };
                continue;
            }
            _ => {}
        }
        chain[i] = Chain::Arg { call: r, k };
        if calls.iter().any(|c| c.r == w.0) {
            continue;
        }
        /* `u[i]`: its index is evaluated with it, as in a built-in's
         * argument (call.rs `mark_arg`): the look-up can be a statement of
         * its own, ahead of where the IR has the index */
        if matches!(m.def(w), Some(Op::LoadUniformIdx { .. })) {
            if let Some(x) = super::glsl_ir::own_index(m, uses, chain, w) {
                if sp == stack.len() {
                    return Err(shape("a look-up's argument of more than 64 values"));
                }
                stack[sp] = x;
                sp += 1;
            }
            continue;
        }
        let Some(&Op::Alu(a, s)) = m.def(w) else { continue };
        for x in &s[..a.arity()] {
            if is_konst(m, x.val) {
                continue;
            }
            if uses[x.val.0 as usize] != 1 {
                return Err(shape("a look-up's argument with a shared value"));
            }
            if sp == stack.len() {
                return Err(shape("a look-up's argument of more than 64 values"));
            }
            stack[sp] = x.val;
            sp += 1;
        }
    }
    Ok(())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The look-up at `v` ([`look_ups`]), built: the sampler's deref, the
    /// coordinate, the projector, the comparator, the offset, then the
    /// bias, level or gradients, and the `nir_tex_instr`
    /// (glsl_to_nir.cpp:2731-2810, gl_nir_linker.c:186-192).
    pub(super) fn look_up(&mut self, v: ValueId) -> Result<DefId, PassError> {
        let l = *self.looks.iter().find(|l| l.r == v.0).ok_or(shape("a look-up that was not planned"))?;
        let args = self.m.origin_args_of(l.args);
        /* a look-up that reads P twice, for the coordinate and for the
         * projector or the comparator, reads the `<name>_retval` of a call
         * in P twice: do_tree_grafting leaves the call a statement */
        if l.reads_twice() && !self.argued.as_slice().contains(&v.0) {
            self.retvals_of(args[0])?;
        }
        let mark = self.mark(self.b.cursor);
        let deref = self.sampler(l)?;
        let arg = |k: usize| args.get(k).copied().ok_or(shape("a look-up's argument"));
        let mut srcs = [(TexSrcType::None, DefId::NONE); 8];
        srcs[0] = (TexSrcType::TextureDeref, deref);
        srcs[1] = (TexSrcType::SamplerDeref, deref);
        let mut n = 2;
        let mut add = |t: TexSrcType, d: DefId| {
            srcs[n] = (t, d);
            n += 1;
        };
        /* a look-up of a mediump or lowp float sampler is 16-bit
         * (precision.rs) */
        let float = l.op != TexOp::Txs && l.ty.sampled == SampledType::Float;
        let half = float && self.medium(v);
        /* a lowered look-up's body reads P's lanes in a tree of its own
         * (precision.rs `proj_lanes`) */
        let size = coord_size(l.ty);
        let lowered = if l.width > size && half { Some(v) } else { None };
        let mut comps = 0;
        if l.op != TexOp::Txs {
            comps = size;
            let p = self.argument(arg(0)?, l.width, lowered)?;
            /* swizzle_for_size(P, size) (builtin_functions.cpp:7845) */
            let coord = if l.width > size { self.proj_lanes(p, &[0, 1, 2, 3][..usize::from(size)])? } else { p };
            add(TexSrcType::Coord, coord);
        }
        /* swizzle(P, last, 1) (:7849-7850) and the comparator's
         * swizzle(P, MAX2(size, SWIZZLE_Z), 1) (:7864), each of a copy of P */
        for (on, t, lane) in [
            (l.proj, TexSrcType::Projector, l.width.saturating_sub(1)),
            (l.compares(), TexSrcType::Comparator, size.max(2)),
        ] {
            if on {
                let p = self.argument(arg(0)?, l.width, lowered)?;
                add(t, self.proj_lanes(p, &[lane])?);
            }
        }
        /* the lanes of a gradient or an offset: the coordinate's less the
         * layer (:7873, :7882) */
        let texel = size - u8::from(l.ty.array);
        if let Some(k) = l.offset_arg() {
            add(TexSrcType::Offset, self.argument(arg(k)?, texel, None)?);
        }
        let k = l.level_arg();
        match l.op {
            TexOp::Txb => add(TexSrcType::Bias, self.argument(arg(k)?, 1, None)?),
            TexOp::Txl | TexOp::Txf | TexOp::Txs => {
                let mut x = self.argument(arg(k)?, 1, None)?;
                if l.op == TexOp::Txl && self.switches_at_half(v) {
                    x = self.mag_switched(x)?;
                }
                add(TexSrcType::Lod, x);
            }
            TexOp::Txd => {
                add(TexSrcType::Ddx, self.argument(arg(k)?, texel, None)?);
                add(TexSrcType::Ddy, self.argument(arg(k + 1)?, texel, None)?);
            }
            _ => {}
        }
        let ty = match (l.op, l.ty.sampled) {
            (TexOp::Txs, _) | (_, SampledType::Int) => AluType::INT32,
            (_, SampledType::Uint) => AluType::UINT32,
            _ if half => AluType::FLOAT16,
            _ => AluType::FLOAT32,
        };
        let mut tex = Tex::new(l.op, l.ty.dim, ty);
        tex.coord_components = comps;
        tex.is_array = l.ty.array;
        tex.is_shadow = l.ty.shadow;
        tex.is_new_style_shadow = l.ty.shadow && l.op != TexOp::Txs;
        tex.can_speculate = true;
        /* nir_tex_instr_dest_size (nir.c) */
        let dest = match l.op {
            TexOp::Txs => (if l.ty.dim == SamplerDim::D3 { 3 } else { 2 }) + u8::from(l.ty.array),
            _ if l.ty.shadow => 1,
            _ => 4,
        };
        let i = self.b.sh.tex_create(tex, &srcs[..n], dest, if half { 16 } else { 32 })?;
        self.b.insert(i)?;
        self.first[v.0 as usize] = self.made_since(mark);
        Ok(self.b.sh.instr(i).def)
    }

    /// Whether the look-up `v` reads a binding of the magnification switch
    /// at 0.5 ([`super::shader_of_keyed`]).
    fn switches_at_half(&self, v: ValueId) -> bool {
        match self.m.def(v) {
            Some(&Op::Tex { sampler, .. }) => {
                1u32.checked_shl(u32::from(sampler)).is_some_and(|b| self.mag_switch & b != 0)
            }
            _ => false,
        }
    }

    /// The level `lod` as lodkey.rs' remap gives it to the hardware, which
    /// magnifies at levels at or below 0: `lod <= 0.5 ? -1.0 : lod`.
    fn mag_switched(&mut self, lod: DefId) -> Result<DefId, PassError> {
        let half = self.b.imm_f32(MAG_SWITCH_C)?;
        let magnify = self.b.imm_f32(MAGNIFY_LOD)?;
        let le = self.b.alu(NirOp::Fge, &[AluSrc::from(half), AluSrc::from(lod)])?;
        Ok(self.b.alu(NirOp::Bcsel, &[AluSrc::from(le), AluSrc::from(magnify), AluSrc::from(lod)])?)
    }

    /// The value of the argument `a` over `width` lanes, made where the
    /// look-up reads it: a copy of its expression ([`Tx::remake`]), and
    /// its `ir_swizzle`'s `mov` (glsl_to_nir.cpp:2623-2628). An argument
    /// is a tree of its own, read at 32 bits (a lowered root through
    /// `f2f32`); `lowered`: the projective coordinate of the lowered
    /// look-up there, read through its parameter in the body's tree
    /// ([`Tx::param_src`], precision.rs).
    fn argument(&mut self, a: Src, width: u8, lowered: Option<ValueId>) -> Result<DefId, PassError> {
        if !is_konst(self.m, a.val) {
            self.remake(a.val)?;
        }
        let mut s = self.src(a, width)?;
        if let Some(v) = lowered {
            s = self.param_src(v, a, width, s)?;
        }
        let whole = self.b.sh.def(s.def).comps == width
            && s.swizzle[..usize::from(width)].iter().enumerate().all(|(i, &l)| l as usize == i);
        let def = if whole { s.def } else { self.swizzle(s, width)? };
        if lowered.is_some() {
            return Ok(def);
        }
        /* an int argument (a texelFetch's) has no other width */
        if int_or_bool(self.m, a.val) {
            return Ok(def);
        }
        self.convert_rhs(def, 32)
    }

    /// The sampler's deref (`evaluate_deref` of `ir->sampler`,
    /// glsl_to_nir.cpp:2731): an element's index first, then the
    /// variable's deref and the element's.
    fn sampler(&mut self, l: LookUp) -> Result<DefId, PassError> {
        let index = match l.elem {
            Some(e) => Some(self.index(u32::from(e))?),
            None => None,
        };
        let var = self.sampler_var(usize::from(l.uniform))?;
        let mut deref = self.b.deref_var(var)?;
        if let Some(k) = index {
            let i = self.b.sh.deref_array_create(deref, k)?;
            self.b.insert(i)?;
            deref = self.b.sh.instr(i).def;
        }
        Ok(deref)
    }

    /// The sampler uniform `u`'s variable, declared at the stage's first
    /// look-up ([`Tx::declare_samplers`]).
    fn sampler_var(&mut self, u: usize) -> Result<VarId, PassError> {
        if self.uniforms[u].is_none() {
            self.declare_samplers()?;
        }
        if self.uniforms[u].is_none() {
            return Err(shape("a look-up of a sampler the plan does not name"));
        }
        Ok(self.uniforms[u])
    }

    /// Every sampler the stage's look-ups name ([`look_ups`]), declared
    /// in the order of the declarations, each once: a sampler by its unit
    /// (the front end numbers the samplers in the source's order, lower.rs
    /// `operand`), a structure's samplers all together at its first unit
    /// ([`Tx::struct_samplers`]). Mesa declares the uniforms in the
    /// source's order (glsl_to_nir.cpp:185, :441) and `get_next_index`
    /// gives the samplers their indices in that order
    /// (gl_nir_link_uniforms.c:798-829), whichever is looked up first;
    /// [`Tx::declare_uniforms`] declares the block's ones first, so the
    /// samplers come after them, a place no word depends on (this file's
    /// head). A sampler whose look-up is not built after all is dropped
    /// with Mesa's unused uniforms (`nir_remove_dead_variables` of the link,
    /// gl_nir_linker.c:4146-4152) before `opaque_indices` numbers them.
    fn declare_samplers(&mut self) -> Result<(), PassError> {
        let m = self.m;
        /* (first unit, the row of the look-up) */
        let mut order = [(0u8, 0usize); lower_samplers::MAX_SAMPLERS];
        let mut n = 0;
        let looks = self.looks.iter().map(|l| usize::from(l.uniform));
        /* a structure whose values the stage reads is live, and its
         * samplers take their indices whether or not a look-up reads one:
         * `opaque_indices` numbers it where they are declared, here in the
         * source's order (the variable of its values stands earlier, among
         * the block's) */
        let live = m.uniforms.iter().enumerate().filter(|(_, u)| {
            u.dword_off == SHC_UNIFORM_NO_BLOCK
                && u.name.contains('.')
                && holds_values(m, root_of(u.name))
                && reads_values(m, root_of(u.name))
        });
        for u in looks.chain(live.map(|(u, _)| u)) {
            let d = m.uniforms[u];
            let first = if d.name.contains('.') {
                struct_rows(m, root_of(d.name)).map(|(_, r)| r.binding).min().unwrap_or(d.binding)
            } else {
                d.binding
            };
            if order[..n].iter().any(|&(f, _)| f == first) {
                continue;
            }
            if n == order.len() {
                return Err(shape("a stage looking up more than 32 samplers"));
            }
            order[n] = (first, u);
            n += 1;
        }
        order[..n].sort_unstable_by_key(|&(f, _)| f);
        for &(_, u) in &order[..n] {
            if !self.uniforms[u].is_none() {
                continue;
            }
            if m.uniforms[u].name.contains('.') {
                self.struct_samplers(u)?;
            } else {
                self.plain_sampler(u)?;
            }
        }
        Ok(())
    }

    /// The variable of the sampler uniform `u`, not in a structure: of its
    /// sampler type, an array of its elements, its declared word.
    fn plain_sampler(&mut self, u: usize) -> Result<(), PassError> {
        let d = self.m.uniforms[u];
        let mut ty = Type::vec(BaseType::Sampler(declared_type(d.gl_type)?), 1);
        ty.array = if d.array_len > 1 { u32::from(d.array_len) } else { 0 };
        self.uniforms[u] = self.b.sh.var_create(Var {
            mode: mode::UNIFORM,
            ty,
            /* its declared word (precision.rs) */
            precision: self.uniform_precision(u)?,
            location: -1,
            location_frac: 0,
            interpolation: 0,
            centroid: false,
            driver_location: 0,
            /* an array's row is named `a[0]` (vars.rs uniform_var) */
            name: d.name.strip_suffix("[0]").unwrap_or(d.name),
        })?;
        Ok(())
    }

    /// The split variables of the structure the sampler row `u` is a
    /// member of ([`member_of`]), all made together ([`Tx::declare_samplers`]), in the
    /// order of the fields (the front end's rows name them in that order;
    /// an array of structures' later elements are elements of the first
    /// one's variables): `gl_nir_link_uniforms` gives the structure's
    /// samplers the next indices field by field where the structure
    /// stands among the uniforms (`get_next_index`,
    /// gl_nir_link_uniforms.c:798-829), read or not, as
    /// [`lower_samplers::opaque_indices`] does to
    /// these variables in their order.
    ///
    /// Of an array of structures (`uniform S s[2]`) the array itself is a
    /// variable too, made here when it holds no value of the block
    /// ([`Tx::declare_uniforms`] makes the others): `update_array_sizes`
    /// resizes it to its last element read. A structure that is no array
    /// is not resized (:203-206), and one of samplers only needs no
    /// variable of its own. Named `lower@<path>` and of no
    /// precision, as `gl_nir_lower_samplers_as_deref` makes them
    /// (`lower_deref`, gl_nir_lower_samplers_as_deref.c:158-165, :201): a
    /// look-up's own width is its value's (precision.rs).
    fn struct_samplers(&mut self, u: usize) -> Result<(), PassError> {
        let m = self.m;
        let root = root_of(m.uniforms[u].name);
        if m.uniforms[u].name.as_bytes().get(root.len()) == Some(&b'[') && !holds_values(m, root) {
            self.whole_struct_var(root)?;
        }
        let mut rows = [0usize; 32];
        let mut n = 0;
        for (j, _) in struct_rows(m, root) {
            if n == rows.len() {
                return Err(shape("a structure of more than 32 sampler rows"));
            }
            rows[n] = j;
            n += 1;
        }
        for &j in &rows[..n] {
            let s = member_of(m, j, m.uniforms[j].binding)?;
            let rep = usize::from(s.rep);
            if !self.uniforms[rep].is_none() {
                continue;
            }
            let name = lower_samplers::member_name(self.arena, lower_samplers::SPLIT_PREFIX, m.uniforms[rep].name)
                .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
            let mut ty = Type::vec(BaseType::Sampler(declared_type(m.uniforms[rep].gl_type)?), 1);
            ty.array = if s.total > 1 { u32::from(s.total) } else { 0 };
            self.uniforms[rep] = self.b.sh.var_create(Var {
                mode: mode::UNIFORM,
                ty,
                precision: 0,
                location: -1,
                location_frac: 0,
                interpolation: 0,
                centroid: false,
                driver_location: 0,
                name,
            })?;
        }
        Ok(())
    }
}
