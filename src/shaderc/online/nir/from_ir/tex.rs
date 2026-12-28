// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The texture look-ups (S14, item H of #11251): GLSL ES 1.00's
//! `texture2D`, `texture2DProj` (vec3 and vec4), `texture2DLod`,
//! `texture2DProjLod`, `textureCube`, `textureCubeLod` and the bias forms,
//! and ES 3.00's `texture`, `textureProj`, `textureLod` and
//! `textureProjLod`, of a float `sampler2D` or `samplerCube`, as Mesa
//! 26.2.1 has them at the translation's point (paths under
//! `src/compiler/glsl/`):
//!
//! - The built-in's body is one `ir_texture` of its parameters
//!   (builtin_functions.cpp `_texture`, :7820-7930): the coordinate is `P`
//!   whole, or, for a projective form, `P.xy` (`swizzle_for_size`, :7845)
//!   and the projector `P`'s last lane (:7849-7850); the level (`ir_txl`,
//!   :7868-7871) or the bias (`ir_txb`, :7926-7929) is a parameter of its
//!   own. A vertex shader's `texture2D` is `ir_tex` too (no level).
//! - A built-in's parameter is replaced by a copy of the argument's
//!   expression at each read (opt_function_inlining.cpp:102-125, :229-247):
//!   a projective form makes `P`'s expression twice, once for the
//!   coordinate and once for the projector ([`Tx::remake`]).
//! - glsl_to_nir's `visit(ir_texture *)` (glsl_to_nir.cpp:2631-2810): the
//!   sampler's deref first (`evaluate_deref`, :2731), then the coordinate,
//!   the projector, the bias or level, each `evaluate_rvalue` in that
//!   order; a `nir_tex_instr` of op `tex`, `txb` or `txl`, the sampler's
//!   dimension, `dest_type` float32 (a `vec4`, :2723-2724) and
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
//! lowered root through `f2f32`, from_ir/precision.rs). An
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
//! unread ones too (lower_samplers.rs `opaque_indices`); an array of
//! structures some of whose samplers the stage does not read is refused
//! unless the stage reads its values too ([`struct_read_whole`]): then the
//! structure array is the translation's variable, which the link resizes
//! as Mesa's (link_uniforms.rs) before its samplers are numbered.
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
//! argument, a matrix product inside an argument, and a grafted
//! right-hand side whose look-up reads a local.

/* the parent's imports and items, as the other files of the translation */
use super::*;

use super::super::lower_samplers;
use super::super::{AluType, SampledType, SamplerDim, SamplerType, Tex, TexOp, TexSrcType};
use super::call::constant_expr;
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
];

/// `GL_SAMPLER_2D`, `GL_SAMPLER_CUBE`.
pub(super) const GL_SAMPLER_2D: u16 = 0x8B5E;
pub(super) const GL_SAMPLER_CUBE: u16 = 0x8B60;

/// One look-up the translation builds ([`look_ups`]).
#[derive(Clone, Copy, Debug)]
pub(super) struct LookUp {
    /// The `Op::Tex` value.
    pub(super) r: u32,
    op: TexOp,
    dim: SamplerDim,
    /// The sampler's declaration in `Module::uniforms`, and the element of
    /// an array of samplers.
    uniform: u16,
    elem: Option<u8>,
    /// The value arguments in `Module::origin_args`: the coordinate, then
    /// the bias or the level.
    args: (u32, u8),
    /// The coordinate's GLSL width (`P`'s, of a projective form).
    width: u8,
    proj: bool,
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
    let is_const = |v: ValueId| matches!(m.def(v), Some(Op::ConstF32(_)));
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        let Op::Tex { dim, shadow, proj: op_proj, ret, sampler, coord, lod, offset } = m.instrs[i] else {
            continue;
        };
        /* a look-up nothing reads is dropped (statements.rs) */
        if chain[i] == Chain::Dead {
            continue;
        }
        if shadow || ret != ScalarType::F32 || offset.is_some() || !matches!(dim, TexDim::D2 | TexDim::Cube) {
            return Err(shape("a look-up of another form than a float sampler2D's or samplerCube's"));
        }
        let Some(Origin::Builtin { id, args, width: p_width }) = m.origin_of(v) else {
            return Err(shape("a look-up the origin table does not name"));
        };
        let name = builtin_call::builtin_name(id).unwrap_or("");
        let srcs = m.origin_args_of(args);
        /* builtin_functions.cpp: `_texture(ir_tex | ir_txb | ir_txl, ...,
         * TEX_PROJECT)` of each name */
        let (op, proj) = match (name, srcs.len()) {
            ("texture2D" | "textureCube" | "texture", 1) => (TexOp::Tex, false),
            ("texture2D" | "textureCube" | "texture", 2) => (TexOp::Txb, false),
            ("texture2DProj" | "textureProj", 1) => (TexOp::Tex, true),
            ("texture2DProj" | "textureProj", 2) => (TexOp::Txb, true),
            ("texture2DLod" | "textureCubeLod" | "textureLod", 2) => (TexOp::Txl, false),
            ("texture2DProjLod" | "textureProjLod", 2) => (TexOp::Txl, true),
            _ => return Err(shape("a look-up whose built-in and arguments the translation does not build")),
        };
        /* the IR's form of it (builtin_call.rs `texture`, `texture_es3`):
         * the bias or level is the second argument; a vertex shader's
         * look-up with no level reads level 0.0, which GLSL does not have */
        let extra = match (op, lod) {
            (TexOp::Tex, TexLod::Implicit) if m.stage == SHC_STAGE_FRAGMENT => None,
            (TexOp::Tex, TexLod::Lod(z)) if m.stage != SHC_STAGE_FRAGMENT && is_const(z.val) => None,
            (TexOp::Txb, TexLod::Bias(x)) | (TexOp::Txl, TexLod::Lod(x)) => Some(x),
            _ => return Err(shape("a look-up whose level in the IR is not its built-in's")),
        };
        if extra.is_some_and(|x| x.val != srcs[1].val) {
            return Err(shape("a look-up whose level in the IR is not its built-in's"));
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
        let width = match (proj, dim) {
            (true, _) => projective_width(m, &m.instrs[i], op_proj, coord, srcs[0], p_width)?,
            (false, TexDim::Cube) => 3,
            (false, _) => 2,
        };
        let (uniform, elem) = sampler_of(m, sampler, dim)?;
        match uses[i] {
            0 => return Err(shape("a look-up nothing reads (GLSL's dead code removal drops it)")),
            1 => {}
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
        let op = LookUp { r: i as u32, op, dim: sampler_dim(dim), uniform, elem, args, width, proj };
        out.push(arena, op).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    }
    Ok(())
}

/// `glsl_sampler_dim` of the IR's dimension (D2 or Cube, [`look_ups`]).
fn sampler_dim(dim: TexDim) -> SamplerDim {
    if dim == TexDim::Cube {
        SamplerDim::Cube
    } else {
        SamplerDim::D2
    }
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
/// array's element k at its binding + k), and the element.
fn sampler_of(m: &Module<'_>, unit: u8, dim: TexDim) -> Result<(u16, Option<u8>), PassError> {
    let at = |u: &&crate::shaderc::online::ir::UniformDecl<'_>| {
        u.dword_off == SHC_UNIFORM_NO_BLOCK
            && (u32::from(u.binding)..u32::from(u.binding) + u32::from(u.array_len.max(1))).contains(&u32::from(unit))
    };
    let k = m.uniforms.iter().position(|u| at(&u)).ok_or(shape("a look-up of no declared sampler"))?;
    let d = m.uniforms[k];
    if d.inner > 1 {
        return Err(shape("a sampler in a structure"));
    }
    let want = if dim == TexDim::Cube { GL_SAMPLER_CUBE } else { GL_SAMPLER_2D };
    if d.gl_type != want {
        return Err(shape("a look-up whose sampler's type is not its form's"));
    }
    if d.name.contains('.') {
        let s = member_of(m, k, unit)?;
        return Ok((s.rep, s.elem));
    }
    let elem = (d.array_len > 1).then(|| unit - d.binding);
    Ok((k as u16, elem))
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
/// An array of structures that holds values of the block too is
/// `update_array_sizes`'s to shrink: its variable is the translation's
/// whole structure array (struct_uniforms.rs), which link_uniforms.rs
/// resizes, and the split variable with it, before
/// lower_samplers.rs `opaque_indices` numbers the samplers per element of
/// the size left (`get_next_index`). The split variable's elements are the
/// front end's rows of the member, one per structure, so element k is
/// structure k's whatever the size.
///
/// A member inside two arrays of structures, or a sampler array inside an
/// array of structures, is Mesa's array of arrays (`samplerCube[4][3]`),
/// which `nir_lower_samplers` folds at constant indices to
/// `binding + i * 3 + j` (nir_lower_samplers.c:28-111, `glsl_get_aoa_size`
/// of each level), and `get_next_index` numbers in that order, the outer
/// element first (gl_nir_link_uniforms.c:797-829). The front end's rows of
/// the member are in the same order (one per structure, a row's own
/// elements after it), so element `i * 3 + j` of the one array here is the
/// same sampler; link_uniforms.rs `resize_split` keeps it so when the
/// outer array is resized.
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

/// The look-ups of a structure's samplers read every element of every one
/// of them. `gl_nir_link_uniforms` gives a structure's samplers their
/// indices all together where the structure stands, read or not
/// (`get_next_index`), and `update_array_sizes` keeps an array of
/// structures whole only when its last element is read; the split
/// variables the translation makes are each one sampler variable
/// ([`member_of`]), which the dead-variable pass and `update_array_sizes`
/// would shrink. So an array of structures some of whose samplers no
/// look-up of the stage reads is refused, not numbered differently from
/// Mesa, unless they are elements past the last one read whose indices
/// move no other ([`unread_trail`]).
///
/// A structure that is no array (`u.m`, `u.s[1].m`, `u.m[2]`) is not
/// resized by `update_array_sizes` (it resizes a variable that is a 1D
/// array, gl_nir_link_uniforms.c:203-206; Mesa's variable is the
/// structure, the split comes after the link), and its samplers take
/// their indices all together while one of them is read: the split
/// variables of the unread ones, made with the others
/// ([`Tx::struct_samplers`]) and dropped by the dead-variable pass, still
/// take theirs (lower_samplers.rs `opaque_indices`), and none is resized
/// (link_uniforms.rs `update_array_sizes`).
///
/// A structure that holds values of the block too is the translation's
/// whole variable with its sampler fields (struct_uniforms.rs), which
/// `opaque_indices` numbers as Mesa does, read or not, while the stage
/// reads one of its values ([`reads_values`]); with none read the dead
/// variable pass drops it, and its samplers are as a structure of samplers
/// only.
fn struct_read_whole(m: &Module<'_>, looks: &[LookUp]) -> Result<(), PassError> {
    for l in looks {
        let d = m.uniforms[usize::from(l.uniform)];
        if !d.name.contains('.') || reads_values(m, root_of(d.name)) {
            continue;
        }
        /* a structure, not an array of structures: Mesa numbers its
         * unread samplers too, and so does opaque_indices */
        if d.name.as_bytes().get(root_of(d.name).len()) == Some(&b'.') {
            continue;
        }
        let root = root_of(d.name);
        let trailing = unread_trail(m, looks, root)?;
        for (j, u) in struct_rows(m, root) {
            for unit in u.binding..u.binding.saturating_add(u.array_len.max(1) as u8) {
                let s = member_of(m, j, unit)?;
                if looks.iter().any(|x| x.uniform == s.rep && x.elem == s.elem) {
                    continue;
                }
                if !trailing.is_some_and(|last| s.elem.is_some_and(|e| e > last)) {
                    return Err(shape(
                        "a structure some of whose samplers no look-up of the stage reads (Mesa numbers them all)",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// The last element the stage reads of the array of structures `root`,
/// when its unread elements after that one take no index Mesa gives
/// another sampler, so they need not be read ([`struct_read_whole`]).
///
/// `update_array_sizes` shrinks Mesa's structure array to its last element
/// read (by either stage); the split variable here keeps its size (link_uniforms.rs
/// skips it), so the unread elements past the last read one still take
/// their indices after the read ones. The read ones' indices are Mesa's
/// when the structure has one sampler member (`get_next_index` gives each
/// member an index per element, so a second member's would move with the
/// size) and the stage reads no sampler declared after the structure (its
/// index would move too). This is the structure passed whole to a function
/// (dEQP's `arrfnarg`, `fun(S s[2])` reading `s[0].source`).
fn unread_trail(m: &Module<'_>, looks: &[LookUp], root: &str) -> Result<Option<u8>, PassError> {
    let mut rows = struct_rows(m, root);
    let Some((first, f)) = rows.next() else { return Ok(None) };
    if !rows.all(|(_, u)| lower_samplers::same_member(u.name, f.name)) {
        return Ok(None);
    }
    let rep = member_of(m, first, f.binding)?.rep;
    let last_unit = struct_rows(m, root).map(|(_, u)| u.binding.saturating_add(u.array_len.max(1) as u8) - 1).max();
    let later = looks.iter().any(|x| {
        let d = m.uniforms[usize::from(x.uniform)];
        !(d.name.contains('.') && root_of(d.name) == root) && last_unit.is_some_and(|l| d.binding > l)
    });
    if later {
        return Ok(None);
    }
    Ok(looks.iter().filter(|x| x.uniform == rep).filter_map(|x| x.elem).max())
}

/// A structure that holds samplers and values whose values the stage
/// reads is the translation's variable among the block's uniforms
/// ([`Tx::declare_uniforms`]), before every sampler variable, and
/// `opaque_indices` numbers its samplers where it stands; Mesa numbers
/// them in the source's order. So a look-up of a sampler declared before
/// such a structure (the front end's units are in the source's order) is
/// refused, not numbered differently from Mesa.
///
/// A look-up of a sampler of another such structure declared before it
/// is not: both variables stand among the block's uniforms in the
/// source's order (the front end's value rows are in it), and
/// `opaque_indices` numbers the two where they stand, as Mesa does
/// (dEQP-GLES2 uniform_api.random.3: `u_var1`, `u_var3` and `u_var4`).
fn struct_holder_first(m: &Module<'_>, looks: &[LookUp]) -> Result<(), PassError> {
    let holder = |root: &str| holds_values(m, root) && reads_values(m, root);
    for u in m.uniforms.iter().filter(|u| u.dword_off == SHC_UNIFORM_NO_BLOCK && u.name.contains('.')) {
        let root = root_of(u.name);
        if !holder(root) {
            continue;
        }
        let first = struct_rows(m, root).map(|(_, r)| r.binding).min().unwrap_or(u.binding);
        for l in looks {
            let d = m.uniforms[usize::from(l.uniform)];
            if d.binding < first && !(d.name.contains('.') && holder(root_of(d.name))) {
                return Err(shape(
                    "a look-up of a sampler declared before a structure holding samplers and values of the uniform block",
                ));
            }
        }
    }
    Ok(())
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
            (Some(Op::Tex { .. }), _) => return Err(shape("a look-up inside a look-up's argument")),
            (_, Some(Origin::MatVec)) => return Err(shape("a matrix product inside a look-up's argument")),
            _ => {}
        }
        chain[i] = Chain::Arg { call: r, k };
        if calls.iter().any(|c| c.r == w.0) {
            continue;
        }
        let Some(&Op::Alu(a, s)) = m.def(w) else { continue };
        for x in &s[..a.arity()] {
            if matches!(m.def(x.val), Some(Op::ConstF32(_))) {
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

/// After [`grafts`]: a look-up in a grafted right-hand side (or in an
/// argument of a call in one) whose arguments read a local. [`grafts`]
/// checks that no store between the graft's store and its read writes a
/// local the right-hand side reads, over the values it walks; it does not
/// walk into a look-up's arguments, so such a look-up is refused.
pub(super) fn grafted(m: &Module<'_>, chain: &[Chain], looks: &[LookUp]) -> Result<(), PassError> {
    /* the value `i` is an argument of `r`'s, or of a call or look-up
     * inside one */
    let inside = |mut i: usize, r: u32| {
        while let Chain::Arg { call, .. } = chain[i] {
            if call == r {
                return true;
            }
            i = call as usize;
        }
        false
    };
    for l in looks {
        let mut x = l.r as usize;
        let grafted = loop {
            match chain[x] {
                Chain::Graft(_) => break true,
                Chain::Arg { call, .. } => x = call as usize,
                _ => break false,
            }
        };
        if !grafted {
            continue;
        }
        let reads_local = (0..m.instrs.len()).any(|i| matches!(m.instrs[i], Op::LoadLocal { .. }) && inside(i, l.r));
        if reads_local {
            return Err(shape("a grafted right-hand side whose look-up reads a local"));
        }
    }
    Ok(())
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The look-up at `v` ([`look_ups`]), built: the sampler's deref, the
    /// coordinate, the projector, the bias or level, then the `tex`, `txb`
    /// or `txl` (glsl_to_nir.cpp:2731-2810, gl_nir_linker.c:186-192).
    pub(super) fn look_up(&mut self, v: ValueId) -> Result<DefId, PassError> {
        let l = *self.looks.iter().find(|l| l.r == v.0).ok_or(shape("a look-up that was not planned"))?;
        let mark = self.mark(self.b.cursor);
        let deref = self.sampler(l)?;
        let args = self.m.origin_args_of(l.args);
        let mut srcs = [(TexSrcType::None, DefId::NONE); 5];
        srcs[0] = (TexSrcType::TextureDeref, deref);
        srcs[1] = (TexSrcType::SamplerDeref, deref);
        let mut n = 2;
        /* a lowered look-up's body reads P's lanes in a tree of its own
         * (precision.rs `proj_lanes`) */
        let lowered = if l.proj && self.medium(v) { Some(v) } else { None };
        let p = self.argument(args[0], l.width, lowered)?;
        /* swizzle_for_size(P, 2) (builtin_functions.cpp:7845) */
        let coord = if l.proj { self.proj_lanes(p, &[0, 1])? } else { p };
        srcs[n] = (TexSrcType::Coord, coord);
        n += 1;
        if l.proj {
            /* swizzle(P, last, 1) (:7849-7850), of a copy of P */
            let p = self.argument(args[0], l.width, lowered)?;
            srcs[n] = (TexSrcType::Projector, self.proj_lanes(p, &[l.width - 1])?);
            n += 1;
        }
        let lod = match l.op {
            TexOp::Txb => Some(TexSrcType::Bias),
            TexOp::Txl => Some(TexSrcType::Lod),
            _ => None,
        };
        if let Some(t) = lod {
            let a = *args.get(1).ok_or(shape("a look-up's level"))?;
            let mut x = self.argument(a, 1, None)?;
            if t == TexSrcType::Lod && self.switches_at_half(v) {
                x = self.mag_switched(x)?;
            }
            srcs[n] = (t, x);
            n += 1;
        }
        /* a look-up of a mediump or lowp sampler is 16-bit (precision.rs) */
        let (ty, bits) = if self.medium(v) { (AluType::FLOAT16, 16) } else { (AluType::FLOAT32, 32) };
        let mut tex = Tex::new(l.op, l.dim, ty);
        tex.coord_components = self.b.sh.def(coord).comps;
        tex.can_speculate = true;
        let i = self.b.sh.tex_create(tex, &srcs[..n], 4, bits)?;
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
        if !matches!(self.m.def(a.val), Some(Op::ConstF32(_))) {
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
        struct_holder_first(m, self.looks)?;
        /* (first unit, the row of the look-up, its dimension) */
        let mut order = [(0u8, 0usize, SamplerDim::D2); lower_samplers::MAX_SAMPLERS];
        let mut n = 0;
        for l in self.looks {
            let u = usize::from(l.uniform);
            let d = m.uniforms[u];
            let first = if d.name.contains('.') {
                struct_rows(m, root_of(d.name)).map(|(_, r)| r.binding).min().unwrap_or(d.binding)
            } else {
                d.binding
            };
            if order[..n].iter().any(|&(f, ..)| f == first) {
                continue;
            }
            if n == order.len() {
                return Err(shape("a stage looking up more than 32 samplers"));
            }
            order[n] = (first, u, l.dim);
            n += 1;
        }
        order[..n].sort_unstable_by_key(|&(f, ..)| f);
        for &(_, u, dim) in &order[..n] {
            if !self.uniforms[u].is_none() {
                continue;
            }
            if m.uniforms[u].name.contains('.') {
                self.struct_samplers(u)?;
            } else {
                self.plain_sampler(u, dim)?;
            }
        }
        Ok(())
    }

    /// The variable of the sampler uniform `u`, not in a structure: of its
    /// sampler type, an array of its elements, its declared word.
    fn plain_sampler(&mut self, u: usize, dim: SamplerDim) -> Result<(), PassError> {
        let d = self.m.uniforms[u];
        let mut ty = Type::vec(
            BaseType::Sampler(SamplerType { dim, array: false, shadow: false, sampled: SampledType::Float }),
            1,
        );
        ty.array = if d.array_len > 1 { u32::from(d.array_len) } else { 0 };
        self.uniforms[u] = self.b.sh.var_create(Var {
            mode: mode::UNIFORM,
            ty,
            /* its declared word (precision.rs) */
            precision: self.uniform_precision(u)?,
            location: -1,
            location_frac: 0,
            interpolation: 0,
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
    /// gl_nir_link_uniforms.c:798-829), as
    /// [`lower_samplers::opaque_indices`] does to
    /// these variables in their order. Named `lower@<path>` and of no
    /// precision, as `gl_nir_lower_samplers_as_deref` makes them
    /// (`lower_deref`, gl_nir_lower_samplers_as_deref.c:158-165, :201): a
    /// look-up's own width is its value's (precision.rs).
    fn struct_samplers(&mut self, u: usize) -> Result<(), PassError> {
        let m = self.m;
        struct_read_whole(m, self.looks)?;
        let root = root_of(m.uniforms[u].name);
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
            let dim = if m.uniforms[rep].gl_type == GL_SAMPLER_CUBE { SamplerDim::Cube } else { SamplerDim::D2 };
            let mut ty = Type::vec(
                BaseType::Sampler(SamplerType { dim, array: false, shadow: false, sampled: SampledType::Float }),
                1,
            );
            ty.array = if s.total > 1 { u32::from(s.total) } else { 0 };
            self.uniforms[rep] = self.b.sh.var_create(Var {
                mode: mode::UNIFORM,
                ty,
                precision: 0,
                location: -1,
                location_frac: 0,
                interpolation: 0,
                driver_location: 0,
                name,
            })?;
        }
        Ok(())
    }
}
