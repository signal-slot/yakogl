// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The translation from the front end's `ir::Module` to the shader NIR:
//! docs/notes/mali-shader-nir.md, sections 4.5 and 4.6, for the stages
//! [`scope::owns`] takes.
//!
//! The output is Mesa's NIR of the same shader after the passes that only
//! undo the form of GLSL IR (`nir_lower_variable_initializers`,
//! `nir_lower_returns`, `nir_inline_functions`, `nir_opt_deref`,
//! `nir_split_var_copies`, `nir_lower_global_vars_to_local`,
//! `nir_lower_var_copies`), that is the NIR right before the first
//! `nir_lower_vars_to_ssa` (gl_nir_linker.c:55), as far as the IR still
//! says it. So the stage's inputs, outputs and uniforms are variables, read
//! with `load_deref` and written with `store_deref`, as glsl_to_nir makes
//! them: Mesa lowers them to `load_input`, `load_ubo` and `store_output`
//! only after a whole round of `gl_nir_opts` on this form
//! (`gl_nir_lower_optimize_varyings`, gl_nir_link_varyings.c:4331, and
//! `st_nir_lower_uniforms`), which answers the note's question Q3 for the
//! deref form. Locals are function temporaries, as in glsl_to_nir.
//!
//! The rules, in the order of `m.body` (the GLSL source order glsl_to_nir
//! walks too):
//!
//! - `ConstF32`: GLSL's `ir_constant`, which glsl_to_nir makes a
//!   `const_temp` variable with a constant initializer, read through a
//!   deref (glsl_to_nir.cpp:2833-2847); nir_lower_variable_initializers
//!   stores the initializers at the top of main in the order of the
//!   variables (nir_lower_variable_initializers.c:68-96), which is the
//!   order glsl_to_nir visits the constants, so the order of their reads
//!   ([`Tx::initializers`]). One `const_temp` per read, of the lanes that
//!   read takes. This replaces the note's "load_const at the first use":
//!   Mesa's NIR at this point has no other form of a constant.
//! - `Alu`: the `nir_op` of glsl_to_nir.cpp's case (:2145-2614), with
//!   `fp_math_ctrl` as that case sets it: `preserve_inf` for `fneg` and
//!   `fabs` (:2152-2160), `preserve_nan | preserve_inf` for `fmin` and
//!   `fmax` (:2496-2516); fast math for the rest (:1901). A source read
//!   through a swizzle is GLSL's `ir_swizzle`, a `mov` (:2623-2628), made
//!   right after its operand's own instructions. glsl_to_nir visits the
//!   operands in order, a whole subtree each: a constant operand is read
//!   before the instructions of the operands after it ([`Tx::alu`]).
//! - `LoadInput`, `LoadUniform`, `LoadLocal`: `deref_var` (and, for a
//!   matrix column or an array element, the index read first, then
//!   `deref_array`: :2916-2929) then `load_deref` of the whole variable or
//!   column.
//! - `StoreOutput`, `StoreLocal`: an assignment. Its left-hand side's
//!   `deref_var` comes first, before the instructions of the assignment
//!   (:1918-1919), which are those since the previous assignment; then the
//!   value through `nir_swizzle` and, for a masked store, the swizzle of
//!   :1934-1947 that spreads the packed value over the written lanes (and
//!   for a store through a swizzled variable, the two swizzles of
//!   `ir_assignment::set_lhs`, ir.cpp:68-120); then `store_deref`.
//!
//! What GLSL IR does before glsl_to_nir and the IR does not keep is
//! rebuilt where the IR says enough, else refused by name:
//!
//! - `do_tree_grafting` ([`grafts`]): a local written whole once and read
//!   once has its right-hand side moved to the read.
//! - A constructor's constant arguments are one assignment, made first
//!   (ast_function.cpp:1534-1597, [`Tx::ctor_constants`]), and each
//!   argument is evaluated in its own assignment ([`defer_rhs`]).
//! - A matrix times a vector: flattened into `flattening_tmp` right before
//!   its statement, in the flattening visitor's order, its vector in
//!   `mat_op_to_vec` when not a variable's read, then `do_mul_mat_vec`
//!   ([`defer_rhs`], [`Tx::mat_vec`]).
//! - What `ast_to_hir` evaluates (a call's or a constructor's constant
//!   argument, a call of constants, a `const` initializer) is a constant
//!   before the GLSL passes ([`glsl_const::fold`], in [`shader_of`]); a
//!   declaration's constant initializer is stored at the top
//!   ([`Tx::initializers`]). Any other operation of constants is GLSL's
//!   operation, built as any other (`x * -2.0` is `fneg` of the literal).
//! - A tree of mins and maxes with constants: what GLSL drops of it and
//!   makes a saturate of (minmax.rs).
//! - Refused: a variable read once for
//!   several users (a built-in's expansion, which Mesa inlines with a read
//!   per use), a local stored whole with a constant other than by its
//!   declaration, or a global never read ([`named_locals`]).
//! - What GLSL drops (a value nothing reads, the assignments to a variable
//!   nothing reads) is not made ([`statements::dropped`]).
//!
//! The front end has lowered some operations early (the note's section
//! 4.2); its origin table (`ir::Module::origin`, section 4.4) says where,
//! and a module without one is refused:
//!
//! - `Origin::Sub`: the `fadd` of an `fneg` is GLSL's `a - b`, Mesa's
//!   `fsub` (glsl_to_nir.cpp:2382-2384); the `fneg` is not made.
//! - `Origin::Div`: the `fmul` of an `frcp` is `a / b`, Mesa's `fdiv`
//!   (:2423-2425); the `frcp` is not made. By a literal the front end
//!   folded the reciprocal; the `fdiv` reads the literal the table kept.
//! - `Origin::MatVec`: the terms of a matrix times a vector, rebuilt as
//!   GLSL IR has them ([`mat_vec_chains`], [`Tx::mat_vec`]) where the
//!   matrix is a uniform's; any other product is refused.
//! - `Origin::IncDec`: `++` and `--`: GLSL adds or subtracts a scalar one
//!   where the IR adds a vector constant or its negation; a post form read
//!   as a value reads a copy (`Origin::PostCopy`), a pre form an
//!   `assignment_tmp` (`Origin::AssignValue`), statements.rs.
//! - `Origin::Builtin`: a built-in whose expansion is one opcode, the same
//!   one Mesa's body has ([`ONE_OPCODE`]), is that opcode. For the others
//!   of [`BODIES`] the front end's expansion (its `Origin::Step` values) is
//!   not made: Mesa's body is built from the call's arguments
//!   (builtins.rs, [`calls`], [`Tx::call`]), each read of a parameter a
//!   copy of the argument's expression, made again ([`Tx::remake`]). Any
//!   other built-in is refused by its name ([`origins`]).
//!
//! An `ffma` the table does not call a matrix term is refused (ES 1.00 has
//! no `fma()`), and so is `ftrunc` (no such built-in in ES 1.00).
//!
//! A value read in one lane into several lanes is built as the source
//! wrote it, which the front end's `Module::splat` says (the IR has the
//! same swizzle for all three): a scalar operand (`v * u.z`) is a `mov` of
//! the lane, read broadcast; a constructor of one scalar (`v * vec4(u.z)`)
//! is that `mov` and a `mov` of it to the constructor's width
//! (ast_function.cpp:1526-1530); a swizzle naming one lane twice
//! (`v * u.zzzz`) is one `mov`. A read the table does not name is refused
//! ([`Tx::src`], [`Tx::rhs`]).
//!
//! The uniforms are declared first, every one in the order of the source,
//! read or not, as glsl_to_nir declares them (`visit_exec_list`,
//! glsl_to_nir.cpp:186, `nir_visitor::visit(ir_variable *)`, :442): the
//! link places the uniforms in the order of their variables
//! ([`Tx::declare_uniforms`], uniforms.rs).
//!
//! Not modelled: the order of the other variables' declarations (Mesa
//! declares the source's locals first, last to first, ast_to_hir.cpp
//! :6090-6096). It shows only in the `decl_var` lines, which the
//! comparison with Mesa drops (the note's section 7.2), and no pass of
//! section 5 reads it.
//!
//! The files of the translation:
//!
//! - mod.rs (this file): [`shader_of`], [`translate`], the state of the
//!   walk ([`Tx`], [`Val`], [`Chain`]) and its core: the sources
//!   and their swizzles ([`Tx::src`], [`Tx::rhs`], [`Tx::value`]), the
//!   builder's place ([`Tx::at`], [`Tx::mark`]), `load_deref` and
//!   `store_deref`.
//! - alu.rs: the walk over the IR values ([`Tx::instr`]) and the
//!   operations ([`Tx::alu`], the operand order [`Tx::reread`]).
//! - assign.rs: an assignment ([`Tx::store`]), its left-hand side made
//!   first, and a constructor's constant lanes ([`Tx::ctor_constants`]).
//! - vars.rs: the variables: inputs, outputs, uniforms, locals,
//!   `const_temp`s and their initializers, deref indices.
//! - uniforms.rs: the uniforms declared in the order of the source
//!   ([`Tx::declare_uniforms`]).
//! - inputs.rs: a fragment shader's varyings and outputs, declared in the
//!   order of the source ([`Tx::declare_inputs`], [`Tx::declare_outputs`]).
//! - uniform_index.rs: a uniform array's element read at a run-time
//!   index ([`Tx::uniform_index_load`]).
//! - call.rs: the built-in calls: which ones are built ([`ONE_OPCODE`],
//!   [`origins`]), their plan ([`calls`]) and their bodies ([`Tx::call`]).
//! - glsl_ir.rs: what GLSL IR does before glsl_to_nir and the IR does not
//!   keep: [`operators`], [`named_locals`], [`grafts`], [`ctors`],
//!   [`defer_rhs`].
//! - minmax.rs: the trees of mins and maxes with constants
//!   ([`minmax::trees`]).
//! - matrix.rs: a matrix times a vector ([`mat_vec_chains`],
//!   [`Tx::mat_vec`]).
//! - tex.rs: the texture look-ups ([`tex::look_ups`], [`Tx::look_up`]).
//! - int_bool.rs: int and bool values (#11251 item D): their constants,
//!   uniforms and locals, conversions, compares, logic and integer
//!   arithmetic ([`int_bool::int_bool`], [`Tx::int_bool_op`],
//!   [`Tx::int_bool_whole`]).
//! - locals.rs: variables of several slots (matrix locals, attributes and
//!   varyings), assignments of a whole matrix, `v[k]`, and the outputs
//!   the front end holds in a local.
//! - precision.rs: the 16-bit values of mediump and lowp
//!   (`lower_precision`'s trees and conversions).
//! - cf.rs: control flow (#11251 item E): `if`, `?:`, `&&`, `||`, loops,
//!   `break`, `continue`, `discard` and the step of a loop, as GLSL IR's
//!   passes leave them ([`cf::structure`], [`cf::lower_jumps`],
//!   [`Tx::walk`]).
//! - mat_ctor.rs: matrix constructors: a global matrix initialized by a
//!   constructor of constants.
//! - aggregates.rs: arrays, structures and matrices of the source (locals
//!   and array varyings), their slots read and written through a
//!   dereference chain at constant and run-time indices, structures
//!   assigned whole.
//! - statements.rs: statement forms ast_to_hir rewrites (a global's
//!   initializer, what GLSL drops, an assignment used as a value, `++` and
//!   `--`), and the shapes the IR does not keep that they meet.
//!
//! - user_calls.rs: calls to the shader's own functions (#11251 item F):
//!   Mesa's `param`, `return_tmp` and `<name>_retval` variables made from
//!   the front end's record of each inlined call ([`user_calls::expand`],
//!   before the GLSL passes), each body a function of its own in the walk
//!   (cf.rs `L::Call`) with its initializers at its top
//!   ([`Tx::call_body`]).
//!
//! - loop_jumps.rs: a loop whose body ends in a jump: its continue
//!   construct, and `nir_lower_continue_constructs`
//!   ([`Tx::continue_construct`], [`loop_jumps::continue_constructs`]).
//!
//! - local_arrays.rs: structure and array parameters of a call: one
//!   `param` variable, the argument copied to it and back whole
//!   ([`local_arrays::copy_in`], [`local_arrays::copy_back`]).
//!
//! - vec_mat.rs: a lowp or mediump vector times a matrix, `v * m`
//!   ([`vec_mat::chains`], [`Tx::vec_mat`]).
//!
//! New work (control flow, precision, user calls, texture look-ups, ...)
//! goes into a file of its own, with its own test file,
//! and adds one `mod` line here.
//!
//! The varyings at this point. Mesa's GLSL linker has paired them but not
//! sorted or packed them (paths under `src/compiler/glsl/` of Mesa 26.2.1;
//! checked on the drm-shim prints of the committed pairs):
//!
//! - Each stage first drops the varyings it never names
//!   (`remove_dead_varyings_pre_linking`, gl_nir_linker.c:1182-1191, at
//!   :4104), after GLSL IR's compile-time passes removed their dead reads
//!   (`do_common_optimization`, glsl_parser_extras.cpp:2286-2291).
//! - `assign_initial_varying_locations` (gl_nir_link_varyings.c:3500-3747)
//!   pairs the vertex shader's outputs, in the order of its variables, with
//!   the fragment inputs of their names, and
//!   `varying_matches_assign_temp_locations` (:2997-3026) gives the n-th
//!   pair `VARYING_SLOT_VAR0 + n`, component 0, in both stages. A varying
//!   not paired keeps location -1 and is still a variable of the stage.
//! - The translation's point is in the link's first `gl_nir_opts`
//!   (:4174-4175). After that whole round come the precision link
//!   (:4177-4181), the unpaired varyings made temporaries
//!   (`remove_unused_shader_inputs_and_outputs`, :3918-3935, at
//!   :4216-4218) and the final places: `assign_final_varying_locations`
//!   (:3769-3915, at :4299-4303) sorts the pairs (vec4, vec2, scalar,
//!   vec3 in each interpolation class, :2494-2505), packs them by
//!   component (:2828-2992), and `gl_nir_lower_packed_varyings` rewrites
//!   the stores and loads of a varying that cannot keep its own variable.
//!   The first print with the final places is the one after
//!   `nir_lower_io_vars_to_temporaries`.
//!
//! The impl's text does not name a location (a `deref_var` names its
//! variable), so only the `decl_var` lines show the places, and
//! `nir_print_shader` lists the IO variables of location 0 to 127 only
//! (nir_print.c:3135-3155). A print shows the temporary places only when a
//! pass of the link's first round printed. A print at this point that
//! declares no varying is one of a vertex shader that stores none, of one
//! whose varyings the fragment shader does not read (location -1), or one
//! older than the link (the locations still -1); no varying is lowered to
//! a temporary, removed or packed before this point.
//!
//! The translation gives the varyings these temporary places, from both
//! stages of the program ([`link_varyings`], [`shader_of`]).

use crate::shaderc::online::arena::Arena;
use crate::shaderc::online::builtin_call;
use crate::shaderc::online::ir::{
    AluOp, InstrId as IrInstr, IoKind, IoSlot, Module, Node, Op, Origin, Prec, ScalarType, Sparse, Splat, Src, ValueId,
};
use crate::shaderc::SHC_STAGE_FRAGMENT;

use super::super::{glsl, MaliError};
use super::builtins::{self, Body, Site};
use super::glsl_const;
use super::link_varyings::{self, Placement};
use super::scope;
use super::{
    fp, mode, nir_builder, AluSrc, BaseType, BlockId, Builder, Cursor, DefId, DerefType, InstrId, Ix, Kind, NirIndex,
    NirIntrinsic, NirOp, PassError, Shader, Stage, Type, Var, VarId,
};
use crate::shaderc::online::arena::AVec;

mod aggregate_select;
mod aggregate_uniform;
mod aggregates;
mod alu;
mod assign;
mod builtin_consts;
mod by_value;
mod call;
mod cf;
mod folded_index;
mod glsl_ir;
mod inputs;
mod int_bool;
mod invariant;
mod io_precision;
mod lanes;
mod local_arrays;
mod locals;
mod loop_jumps;
mod lowerp_args;
mod mat_ctor;
mod matrix;
mod matrix_arg;
mod matrix_params;
mod minmax;
mod precision;
mod reassoc;
mod statements;
mod struct_uniforms;
mod sysvals;
mod tex;
mod uniform_index;
mod uniforms;
mod user_calls;
mod vars;
mod vec_mat;

use by_value::{ByValue, Id24};
pub(super) use call::ONE_OPCODE;
use call::{calls, origins, Call};
#[cfg(any(test, feature = "host-test"))]
pub use cf::HELD as CONTROL_FLOW_HELD;
use glsl_ir::{ctors, defer_rhs, grafts, named_locals, operators};
pub use int_bool::int_or_bool;
pub(super) use int_bool::{const_op, constant_value, conversion, is_konst};
#[cfg(any(test, feature = "host-test"))]
pub use invariant::any as has_invariant_output;
pub use locals::is_matrix_local;

/// Whether local `l` is a slot of an array or structure of the source, or
/// of an array or matrix output the front end holds in locals
/// (aggregates.rs): the classifier's test for a local of several slots
/// ([`scope::owns`]).
pub(super) fn is_aggregate_slot(m: &Module<'_>, l: usize) -> bool {
    aggregates::local_slot(m, l).is_some()
}

/// Whether local `l` is a slot of the copy `S t = u` that the front end
/// makes of a structure uniform `u` to compare it (`u == v`, `u != v`:
/// lower.rs `struct_temp`), a local of no declaration of the source's.
/// GLSL compares the uniform's variable itself, and the slot's one store
/// of a leaf's whole read, read once, is the right-hand side that tree
/// grafting moves to the read (the aggregate compare of glsl_to_nir is
/// one compare per leaf, joined with `iand` for `==` and `ior` for `!=`).
pub(super) fn is_uniform_copy_slot(m: &Module<'_>, l: usize) -> bool {
    uniform_copy_of(m, l).is_some()
}

/// The GL name of the structure uniform's leaf (`s.f`) that local `l`, a
/// slot of such a copy ([`is_uniform_copy_slot`]), holds.
pub(super) fn uniform_copy_of<'a>(m: &Module<'a>, l: usize) -> Option<&'a str> {
    if aggregates::local_slot(m, l).is_some() {
        return None;
    }
    let mut stores = m.instrs.iter().enumerate().filter_map(|(i, op)| match *op {
        Op::StoreLocal { local, index: None, src, .. } if local.0 as usize == l => Some((i, src)),
        _ => None,
    });
    let (Some((i, src)), None) = (stores.next(), stores.next()) else { return None };
    let Some(Origin::Whole { rhs: crate::shaderc::online::ir::MatRhs::Variable, .. }) = m.origin_of(ValueId(i as u32))
    else {
        return None;
    };
    let Some(&Op::LoadUniform { dword_off, .. }) = m.def(src.val) else { return None };
    m.uniforms
        .iter()
        .find(|u| {
            (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1)))
                .contains(&u32::from(dword_off))
        })
        .map(|u| u.name)
}
pub(super) use matrix::column_of;
use matrix::mat_vec_chains;
/* not test-only: the classifier reads Mesa's classes in the product
 * (scope.rs `owns`, since 40f533d53) */
pub use precision::mesa_classes;
use tex::LookUp;
pub use user_calls::{declaring_calls, is_param_slot};
pub(super) use user_calls::{Body as CallBody, Role};
pub use vars::UNPLACED_ATTRIB;

/// The NIR of the stage `m` (the front end's module) at the point before
/// `nir_lower_vars_to_ssa`: the classifier ([`scope::owns`]), the GLSL
/// passes of the new path (`glsl::passes_nir`), then the translation. The
/// shader lives in `arena`, which also holds the passes' rewrite.
///
/// `partner` is the program's other stage, lowered by the same front end
/// as `m`: the link places the varyings by both stages
/// ([`link_varyings`]). The caller has the program: glLinkProgram gives
/// both stages' sources, which the old path also pairs by name
/// (mod.rs `reads_at_vertex_locations`); the tests take the committed
/// pair's other file. Without it a stage that uses a varying is refused
/// ([`link_varyings::alone`]).
///
/// The shader's instruction table is at `arena`'s far end when no other
/// vector held it ([`Shader::instrs_to_far_end`]); the caller gives it
/// back with [`Shader::instrs_from_far_end`] once it has packed the
/// shader, so that the other stage's translation can take it.
pub fn shader_of<'r, 'a>(
    m: &Module<'a>,
    partner: Option<&Module<'_>>,
    fp16: &dyn Fn(&str) -> bool,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    shader_of_bound(m, partner, fp16, None, arena)
}

/// [`shader_of`] of a vertex stage whose attributes the program's link
/// placed (glBindAttribLocation): `bound` names, by the location the
/// module's declaration has (the source's own, one per attribute and
/// column), the location the link gave it, None for one it did not place.
/// The module stays at the source's locations, where each load names one
/// declaration, so two attributes bound to one location stay two
/// variables at that location, as Mesa keeps them until `nir_lower_io`
/// (gl_assign_attribute_or_color_locations, gl_nir_linker.c:4108, writes
/// `var->data.location` alone).
pub fn shader_of_bound<'r, 'a>(
    m: &Module<'a>,
    partner: Option<&Module<'_>>,
    fp16: &dyn Fn(&str) -> bool,
    bound: Option<&'a [Option<u8>]>,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    shader_of_keyed(m, partner, fp16, bound, 0, arena)
}

/// [`shader_of_bound`] with the ES 2.0 magnification switch: a look-up at
/// an explicit level of a sampler binding in `mag_switch` (bit b: binding
/// b, [`crate::shaderc::LodKey::mag_switch`]) reads its level through
/// lodkey.rs' remap, `lod <= 0.5 ? -1.0 : lod` ([`Tx::look_up`]). Mesa has
/// no such step; with 0 the shader is Mesa's.
pub fn shader_of_keyed<'r, 'a>(
    m: &Module<'a>,
    partner: Option<&Module<'_>>,
    fp16: &dyn Fn(&str) -> bool,
    bound: Option<&'a [Option<u8>]>,
    mag_switch: u32,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    /* the classes as Mesa's lower_precision gives them, which this path
     * builds (precision.rs `mesa_classes`) */
    let mesa = precision::mesa_classes(m)?;
    let m = &mesa;
    scope::owns(m, fp16, arena)?;
    /* the varyings' places, from the front end's modules as Mesa's link
     * sees the stages after glsl_to_nir */
    let place = match partner {
        None => {
            link_varyings::alone(m, arena)?;
            None
        }
        Some(p) if m.stage == SHC_STAGE_FRAGMENT => Some(Placement::of(p, m, arena)?),
        Some(p) => Some(Placement::of(m, p, arena)?),
    };
    /* the module is the caller's, who reads it again: the rewrites make
     * their tables above it */
    let mark = arena.used();
    match rewritten(m, mark, place, fp16, bound, mag_switch, true, arena) {
        Err(e) if reopened(&e) => {
            // SAFETY: the translation that failed returned nothing, and
            // `m`, `place` and `bound` were made before `mark`.
            unsafe { arena.reset_to(mark) };
            rewritten(m, mark, place, fp16, bound, mag_switch, false, arena)
        }
        r => r,
    }
}

/// The walk named a variable again that one of its pieces had lowered
/// (user_calls.rs `Tx::close_piece`): no verdict on the shader. The
/// translation is made again without pieces, from the module it was given
/// ([`shader_of_keyed`]; of [`shader_of_owned`], its caller), and every
/// variable waits for the whole `nir_lower_vars_to_ssa` as before.
const REOPENED: PassError =
    PassError::Refused { pass: "from_ir", shape: "a variable named after its piece was lowered" };

/// Whether `e` is the translation's request to be made again without
/// pieces (`pieces` false of [`shader_of_owned`]). By value: a constant's
/// text has no single address, a crate that inlines this may hold a copy.
pub fn reopened(e: &PassError) -> bool {
    *e == REOPENED
}

/// In [`Tx::locals`]: the local's variable was lowered by its piece and
/// gave its place in the shader's table to a later variable
/// (user_calls.rs `Tx::close_piece`). Whoever reads the entry answers
/// [`REOPENED`]: the walk names a variable that is no longer there.
const GAVE: VarId = VarId(u32::MAX - 1);

/// Host tests: how many translations asked to be made again without pieces
/// on their own, [`REOPEN_ALL`]'s not counted
/// (tests/mali_snir_arena_varslots.rs).
#[cfg(any(test, feature = "host-test"))]
pub static REOPENS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Host tests: every local a piece's variables hold is taken as the
/// piece's call's own, whatever the module says of who names it
/// (user_calls.rs `Pieces::owner`), so that a test has a local that is
/// named after its variable gave its place away. No program is known to
/// name one: the module's record is what keeps a local named later out of
/// its piece (tests/mali_snir_arena_varslots.rs).
#[cfg(any(test, feature = "host-test"))]
pub static OWN_ALL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Host tests: of the last translation of each stage (the vertex shader's,
/// the fragment shader's) that ended, the places its variable table had
/// when the walk ended and the variables the walk made. A variable a piece
/// lowered gives its place to a later one (lower_vars_to_ssa.rs
/// `give_slots`), so the first is the smaller
/// (tests/mali_snir_arena_varslots.rs).
#[cfg(any(test, feature = "host-test"))]
pub static VAR_SLOTS: [[core::sync::atomic::AtomicUsize; 2]; 2] =
    [const { [const { core::sync::atomic::AtomicUsize::new(0) }; 2] }; 2];

/// Host tests: every translation with pieces asks to be made again
/// without ([`reopened`]), so that a test compiles a program by that way
/// (tests/mali_snir_arena_ssa.rs). No program is known to take it.
#[cfg(any(test, feature = "host-test"))]
pub static REOPEN_ALL: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// [`shader_of_keyed`] of a module the caller gives up: of `m`'s tables,
/// those at or above the arena's mark `own` are the translation's from the
/// start, and so is everything else there. The first rewrite then packs
/// the module down to `own`, and the tables it replaced do not lie under
/// the walk, the translation's deepest point: on dEQP's
/// uniform_api.random.3, .23 and .79 the front end's module is 340 to
/// 550 KB, nearly all of it replaced (docs/notes/mali-shader-nir.md, "The
/// scratch arena"). `place` is the program's varyings, which the caller
/// made below `own` ([`Placement::of`]); the stage is one of a program.
///
/// # Safety
/// Nothing allocated in `arena` at or above `own` is read or written again
/// but through the shader returned: `m` and every table of it there are
/// dangling once this returns, and `place`, `bound` and what `fp16` reads
/// lie below `own`.
///
/// `pieces`: the walk lowers each call's variables as it builds the call
/// (user_calls.rs `Tx::close_piece`). An error that is [`reopened`] then
/// asks for the translation again with `pieces` false, from the module as
/// the front end makes it: this one's is gone.
pub unsafe fn shader_of_owned<'r, 'a>(
    m: &Module<'a>,
    own: usize,
    place: Placement<'a>,
    fp16: &dyn Fn(&str) -> bool,
    bound: Option<&'a [Option<u8>]>,
    mag_switch: u32,
    pieces: bool,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    let mesa = precision::mesa_classes(m)?;
    scope::owns(&mesa, fp16, arena)?;
    rewritten(&mesa, own, Some(place), fp16, bound, mag_switch, pieces, arena)
}

/// The module `m` in the class ([`scope::owns`]) through the rewrites
/// ahead of the translation, and translated. What the arena holds at or
/// above `mark` is the rewrites' to give back, `m`'s tables there too;
/// `place` and `bound` lie below it.
fn rewritten<'r, 'a>(
    m: &Module<'a>,
    mark: usize,
    place: Option<Placement<'a>>,
    fp16: &dyn Fn(&str) -> bool,
    bound: Option<&'a [Option<u8>]>,
    mag_switch: u32,
    pieces: bool,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    /* from here to the translation the module is rewritten step by step,
     * each step a new copy of its tables beside the last one's. A step
     * reads the last module and the calls' tables alone, and so does the
     * translation: after each step that made a module, everything else
     * the steps allocated is given back ([`keep_module`]) */
    let mut m = *m;
    let mut user = user_calls::Calls::NONE;
    // SAFETY (each `keep_module` below): of what the steps allocated from
    // `mark` on, only `m`, `user` and the step's result are read after the
    // step, and the result replaces `m` (and `user`) before the call;
    // `place`, `bound` and what `fp16` reads were made before `mark`, and
    // so were the tables of the caller's module that a step keeps.
    /* the calls' variables, before anything reads the module as GLSL IR
     * (user_calls.rs) */
    if let Some((x, c)) = user_calls::expand(&m, arena)? {
        (m, user) = unsafe { keep_module(x, c, mark, arena) }?;
    }
    /* what ast_to_hir evaluates, before the GLSL passes as in Mesa */
    if let Some(x) = glsl_const::fold(&m, user.roles, user.bodies, arena)? {
        (m, user) = unsafe { keep_module(x, user, mark, arena) }?;
    }
    /* before the GLSL passes, which read the table too */
    origins(&m)?;
    int_bool::conversions_folded(&m)?;
    /* a constant expression reassociate_constant moves, its value */
    if let Some(x) = glsl_const::reassociated(&m, glsl_const::evaluate_grafted(&m, arena)?, arena)? {
        m = x;
    }
    (m, user) = unsafe { keep_module(m, user, mark, arena) }?;
    /* the same for an integer sum or product, whose constant
     * expressions NIR folds exactly */
    if let Some(x) = glsl_const::reassociated_int(&m, glsl_const::evaluate_grafted(&m, arena)?, arena)? {
        m = x;
    }
    (m, user) = unsafe { keep_module(m, user, mark, arena) }?;
    glsl_const::reassociation(&m, glsl_const::evaluate_grafted(&m, arena)?, arena)?;
    (m, user) = unsafe { keep_module(m, user, mark, arena) }?;
    /* in the class every float is highp: a fragment shader is a highp one */
    /* a store to a call's `param` or `return_tmp` is the call's argument
     * or the callee's return value, an rvalue of the `ir_call` or the
     * `ir_return` that GLSL's do_rebalance_tree handles (user_calls.rs) */
    let call_var = |l: crate::shaderc::online::ir::LocalId| {
        matches!(user.roles.get(l.0 as usize), Some(Role::Param | Role::Return))
    };
    let rw = glsl::passes_nir(&m, m.stage == SHC_STAGE_FRAGMENT, fp16, &call_var, arena)?;
    /* passes_nir renumbers nothing and keeps each value's width (a
     * rebalanced tree is of one type, a swapped constant moves only
     * within one width) but for the scalar `update_type` makes of two
     * constants, whose exact width its shape gives */
    if let Some((instrs, shape)) = rw {
        m = shape.module(instrs, &m);
    }
    let (m, user) = unsafe { keep_module(m, user, mark, arena) }?;
    let mut sh = translate(&m, mark, place, user, bound, mag_switch, pieces, arena)?;
    /* a statement moved ahead of a value it reads would read a register
     * nobody wrote */
    if !sh.computed_in_order() {
        return Err(shape("a value read ahead of the place it is made in"));
    }
    /* a call's result is a local of the module, stored once (user_calls.rs) */
    let declared = |name: &str| {
        let of_source = |l: usize| user.roles.get(l) != Some(&Role::Retval);
        m.locals.iter().enumerate().any(|(l, d)| d.name == name && of_source(l))
    };
    if !sh.temporaries_in_order(declared).map_err(|_| PassError::Mali(MaliError::OutOfScratch))? {
        return Err(shape("a compiler temporary read ahead of its store"));
    }
    sh.validate("the translation to NIR");
    Ok(sh)
}

/// Give back what the module's rewrites allocated from `mark` on but the
/// module `m` and the calls' tables `user`, which move down to `mark`
/// (`lower::relocate_with`, the front end's own compaction of a module):
/// each rewrite left a copy of the instruction tables and its work beside
/// the last one's, several modules' worth under the translation's own
/// tables, and on dEQP's uniform_api.random.3 and .23 more than the
/// product's whole scratch (docs/notes/mali-shader-nir.md, "The scratch
/// arena").
///
/// # Safety
/// Nothing allocated at or above `mark` but `m`'s tables and names and
/// `user`'s tables is read or written again.
unsafe fn keep_module<'a>(
    m: Module<'a>,
    user: user_calls::Calls<'a>,
    mark: usize,
    arena: &Arena<'a>,
) -> Result<(Module<'a>, user_calls::Calls<'a>), PassError> {
    use crate::shaderc::online::lower::{relocate_with, Carried, Lowered};
    use crate::shaderc::online::reflect::Reflection;
    let none = Reflection {
        es3: false,
        declared: &[],
        varying_builtins: [false; 3],
        uniforms: &[],
        attribs: &[],
        varyings: &[],
        outputs: &[],
        uniform_dwords: 0,
        blocks: &[],
        block_members: &[],
    };
    let mut carried = [Carried::of(user.bodies), Carried::of(user.roles)];
    let l = relocate_with(arena, Lowered { module: m, reflection: none }, "", mark, &mut carried)
        .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    // SAFETY: each table is where `relocate_with` says it is now, whole and
    // unchanged, in the arena's buffer.
    let user = unsafe {
        user_calls::Calls {
            bodies: core::slice::from_raw_parts(carried[0].ptr as *const _, user.bodies.len()),
            roles: core::slice::from_raw_parts(carried[1].ptr as *const _, user.roles.len()),
        }
    };
    Ok((l.module, user))
}

/// What the arena held when the last translation's walk started, in bytes
/// from the arena's start: handed out and in no free block. For the test
/// that bounds it (tests/mali_snir_arena_giveback.rs).
#[cfg(any(test, feature = "host-test"))]
pub static WALK_HELD: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// The translation alone, of a module in the class; `place` the program's
/// varyings ([`Placement::of`]), None for a stage that uses none. Of `m`'s
/// tables, those at or above the arena's `mark` are the translation's own
/// (a rewrite's, [`keep_module`]); the others are the caller's, who reads
/// them again.
///
/// `pieces`: the variables of each call `main` makes go to SSA when the
/// call is built (user_calls.rs `Tx::close_piece`), and the entries of
/// their loads' and stores' serve what the walk makes next. A walk that
/// names such a variable again made no shader: [`REOPENED`].
fn translate<'r, 'a>(
    m: &Module<'a>,
    mark: usize,
    place: Option<Placement<'a>>,
    user: user_calls::Calls<'a>,
    bound: Option<&'a [Option<u8>]>,
    mag_switch: u32,
    pieces: bool,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    let stage = if m.stage == SHC_STAGE_FRAGMENT { Stage::Fragment } else { Stage::Vertex };
    let mut sh = Shader::new(arena, stage)?;
    let walked = translate_into(&mut sh, m, mark, place, user, bound, mag_switch, pieces, arena);
    /* the entries the pieces discarded and nothing took stay dead ones */
    sh.forget_discarded();
    #[cfg(any(test, feature = "host-test"))]
    let again = pieces && REOPEN_ALL.load(core::sync::atomic::Ordering::Relaxed);
    #[cfg(not(any(test, feature = "host-test")))]
    let again = false;
    /* the walk's own request too (a local whose variable gave its place
     * away, [`GAVE`]): the instruction table goes back whichever way the
     * request came, or the translation made next finds the far end held */
    let asked = sh.reopened() || walked.as_ref().is_err_and(reopened);
    if asked || again {
        #[cfg(any(test, feature = "host-test"))]
        if asked {
            REOPENS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
        /* the far end goes back with the shader nothing reads */
        sh.drop_instrs();
        return Err(REOPENED);
    }
    walked.map(|()| sh)
}

/// [`translate`] into the new shader `sh`.
fn translate_into<'r, 'a>(
    sh: &mut Shader<'r, 'a>,
    m: &Module<'a>,
    mark: usize,
    place: Option<Placement<'a>>,
    user: user_calls::Calls<'a>,
    bound: Option<&'a [Option<u8>]>,
    mag_switch: u32,
    pieces: bool,
    arena: &'r Arena<'a>,
) -> Result<(), PassError> {
    /* the instruction table grows all through the walk while the walk
     * allocates after it: at the arena's far end it grows in place
     * (the caller gives the far end back, `Shader::instrs_from_far_end`) */
    sh.instrs_to_far_end()?;
    /* the pieces are ranges of the variables' creation numbers */
    sh.number_vars()?;
    let n = m.instrs.len();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    if n > Id24::COUNT {
        return Err(shape("a stage of more than 2^24 values"));
    }
    let vals = arena.alloc_filled(n, Val::NONE).map_err(oom)?;
    let uses = arena.alloc_filled(n, 0u16).map_err(oom)?;
    let chain = arena.alloc_filled(n, Chain::No).map_err(oom)?;
    let first = arena.alloc_filled(n, InstrId::NONE).map_err(oom)?;
    let (mut holder, mut nested, mut forms) = (ByValue::new(), ByValue::new(), ByValue::new());
    let locals = arena.alloc_filled(m.locals.len(), VarId::NONE).map_err(oom)?;
    let uniforms = arena.alloc_filled(m.uniforms.len(), VarId::NONE).map_err(oom)?;
    let inputs = arena.alloc_filled(m.inputs.len(), VarId::NONE).map_err(oom)?;
    let outputs = arena.alloc_filled(m.outputs.len(), VarId::NONE).map_err(oom)?;
    let absorbed = arena.alloc_filled(n, false).map_err(oom)?;
    origins(m)?;
    count_uses(m, uses);
    /* gl_FragData's index at a run-time index (vars.rs) */
    vars::frag_data_index_uses(m, uses);
    aggregates::index_reads(m, uses, chain)?;
    /* a vector's lane at a run-time index (lanes.rs) */
    lanes::lane_reads(m, uses, chain)?;
    aggregates::holders(m, user.roles)?;
    /* a lone dereference GLSL reads at 32 bits (statements.rs) */
    let relaxed;
    let m = match statements::lone_medium_reads(m, arena)? {
        Some(prec) => {
            relaxed = Module { prec, ..*m };
            &relaxed
        }
        None => m,
    };
    /* GLSL's constant expressions of the source's values (glsl_const.rs):
     * a constant `if` condition, the constant initializers */
    let k = glsl_const::evaluate(m, arena)?;
    cf::count_cond_uses(m, k, uses)?;
    statements::dropped(m, k, user.roles, uses, chain, arena)?;
    statements::chains(m, uses, chain)?;
    statements::post_copies(m, chain)?;
    vars::aliased_attributes(m)?;
    let mut call_list = AVec::new();
    calls(m, uses, chain, arena, &mut call_list)?;
    let call_list: &'a [Call] = call_list.into_slice();
    let mut looks = AVec::new();
    tex::look_ups(m, uses, chain, call_list, arena, &mut looks)?;
    let looks: &'a [LookUp] = looks.into_slice();
    operators(m, uses, absorbed)?;
    int_bool::int_bool(m, uses, chain, absorbed)?;
    cf::steps_by_one(m, uses, absorbed)?;
    named_locals(m, chain, user.roles)?;
    locals::matrices(m, uses, chain, user.roles)?;
    locals::copy_outs(m, uses, chain)?;
    aggregates::copy_ins(m, uses, chain)?;
    /* the control flow as GLSL IR has it (cf.rs) */
    let tree = cf::structure(m, k, uses, chain, user.bodies, arena)?;
    let steps = cf::steps(m, tree, arena)?;
    let conds = cf::cond_marks(m, tree, arena)?;
    cf::calls_in_conds(m, conds)?;
    int_bool::narrow_in_conds(m, conds)?;
    let selects = cf::selects(m, arena)?;
    mat_vec_chains(m, uses, chain);
    /* a vector times a matrix (vec_mat.rs) */
    vec_mat::chains(m, uses, chain);
    vec_mat::of_statements(m, uses, chain);
    grafts(m, uses, chain, &mut nested, call_list, steps, conds, selects, user.roles, arena)?;
    vec_mat::grafted(m, uses, chain, call_list);
    /* a matrix constructor's converted scalar (mat_ctor.rs) */
    mat_ctor::defer_scalars(m, uses, chain)?;
    reassoc::integer_trees(m, uses, chain, k)?;
    /* GLSL's reassociate_constant in a grafted tree (reassoc.rs): the
     * instructions as do_algebraic leaves them */
    let swapped;
    /* the source's module: what is a constant expression is the
     * source's, not the swapped copy's */
    let source = m;
    let m = match reassoc::across_grafts(m, uses, chain, arena)? {
        Some(instrs) => {
            swapped = Module { instrs, ..*m };
            &swapped
        }
        None => m,
    };
    ctors(m, chain, call_list);
    aggregates::record_ctor_fields(m, chain);
    let ahead = call::arguments_of_a_later_block(m, chain, steps, arena)?;
    cf::defer_conds(m, uses, chain, &mut holder, steps, tree, selects, arena)?;
    defer_rhs(m, uses, chain, &mut holder, steps, selects, (call_list, looks, ahead), arena)?;
    let tree = cf::lower_jumps(tree, arena)?;
    minmax::trees(m, uses, chain, call_list, &mut forms, arena)?;
    statements::assign_values(m, chain)?;
    /* the constant initializers of the source's locals, last declared
     * first ([`Tx::initializers`]), of the source's values: a swap of
     * `reassociate_constant` can make a grafted local's right-hand side
     * the product of the constants it moved, which is no initializer of
     * the source (`float t = x * 2.0; y = t * 0.5;`): `k` */
    let mut inits = AVec::new();
    for i in (0..n).rev() {
        let v = ValueId(i as u32);
        let (Some(Origin::Init { .. }), Op::StoreLocal { local, .. }) = (m.origin_of(v), m.instrs[i]) else { continue };
        /* a local nothing reads has no declaration left (statements.rs) */
        if chain[i] == Chain::InitTmp {
            continue;
        }
        if let Some(b) = glsl_const::initializer(source, k, v)? {
            inits.push(arena, (local.0, b)).map_err(oom)?;
        }
    }
    /* and the matrix locals' (mat_ctor.rs) */
    mat_ctor::local_initializers(source, k, chain, arena, &mut inits)?;
    inits.as_mut_slice().sort_unstable_by_key(|x: &(u32, [u32; 4])| core::cmp::Reverse(x.0));
    let inits: &'a [(u32, [u32; 4])] = inits.into_slice();
    let globals = statements::global_initializers(m, arena)?;
    /* the analyses the walk does not read go back before it starts, and
     * the walk's tables take their room (the arena's free blocks): GLSL's
     * constant values `k`, read up to the initializers above, and the
     * blocks' steps and the selects, read by the grafting and the
     * deferrals above. On dEQP's uniform_api.random.3 vertex shader that
     * is 310 KB of the 1.8 MB the analyses held under the walk */
    // SAFETY: nothing reads `k`, `steps` or `selects` from here on: the
    // walk's state (`Tx`) holds none of them, and no table made above
    // refers into them (each is a slice of plain values).
    unsafe {
        arena.give_back(selects);
        arena.give_back(steps);
        arena.give_back(&*k);
    }
    /* and the module's nodes, whose control flow the walk has from `tree`,
     * when they are the translation's own and the walk reads none */
    let mut walked = *m;
    if !walk_reads_nodes(m) && arena.offset_above(mark, m.nodes.as_ptr() as *const u8).is_some() {
        // SAFETY: the nodes were made for this translation (`mark`), whose
        // caller reads no module of its own again. The modules made above
        // that name them (`source`, `relaxed`, `swapped`) are read no more,
        // but through `walked`, which has none; `tree` holds copies.
        unsafe { arena.give_back(m.nodes) };
        walked.nodes = &[];
    }
    /* and what the front end recorded of each value, which for most is
     * nothing: the walk has the lists of the others (ir.rs `Sparse`) */
    // SAFETY (both): as for the nodes, and `walked` has the list alone
    // where the table went back.
    if let Some(list) = unsafe { listed(m.origin, mark, arena) }? {
        (walked.origin, walked.origin_list) = (&[], list);
    }
    if let Some(list) = unsafe { listed(m.splat, mark, arena) }? {
        (walked.splat, walked.splat_list) = (&[], list);
    }
    let m = &walked;
    #[cfg(any(test, feature = "host-test"))]
    WALK_HELD.store(arena.used() - arena.reusable(), core::sync::atomic::Ordering::Relaxed);
    let at = sh.after_impl();
    {
        let start = sh.start_block();
        let b = Builder::at(sh, at);
        let mut t = Tx {
            m,
            arena,
            b,
            vals,
            chain,
            uses,
            absorbed,
            forms,
            flat: ByValue::new(),
            first,
            holder,
            nested,
            locals,
            uniforms,
            inputs,
            bound,
            mag_switch,
            outputs,
            consts: AVec::new(),
            record_ctors: AVec::new(),
            inits,
            globals,
            wrapper_consts: 0,
            mat_consts: AVec::new(),
            param_mat_consts: AVec::new(),
            conds,
            calls: call_list,
            looks,
            ahead,
            place,
            start,
            block: start,
            decls: AVec::new(),
            selected: AVec::new(),
            retvals: AVec::new(),
            argued: AVec::new(),
            firsts: AVec::new(),
            flags: AVec::new(),
            last_store: InstrId::NONE,
            stmts: AVec::new(),
            lowerps: AVec::new(),
            half: false,
            region: 0,
            roles: user.roles,
            ret_flags: AVec::new(),
            init_slots: AVec::new(),
            init_order: AVec::new(),
            pieces: user_calls::Pieces::new(m, user.bodies, pieces, arena)?,
        };
        t.declare_uniforms()?;
        t.declare_inputs()?;
        t.declare_outputs()?;
        /* the body, its control flow and its returns as cf.rs says */
        t.main_body(tree)?;
        let top = t.b.sh.block_first_instr(start);
        t.initializers()?;
        /* glsl_to_nir's nir_lower_continue_constructs, its undefs where
         * they are once the initializers are stored (loop_jumps.rs) */
        loop_jumps::continue_constructs(t.b.sh, top)?;
        t.main_return_flag()?;
        /* an invariant output's exact (invariant.rs) */
        #[cfg(any(test, feature = "host-test"))]
        t.record_value_tables();
        let Tx { b, outputs, .. } = t;
        invariant::exact(b.sh, m, outputs, !user.bodies.is_empty(), arena)?;
        /* the walk is over and none of its tables that name a variable
         * is read again (`Tx`'s `locals`, `uniforms`, `inputs`, `outputs`
         * and `flat`, its lists of constants, record constructors,
         * selects, return values and flags): the variables go to the
         * order they were made in, and their creation numbers are
         * dropped */
        #[cfg(any(test, feature = "host-test"))]
        for (to, x) in
            VAR_SLOTS[usize::from(m.stage == SHC_STAGE_FRAGMENT)].iter().zip([b.sh.num_vars(), b.sh.next_var_number()])
        {
            to.store(x as usize, core::sync::atomic::Ordering::Relaxed);
        }
        b.sh.vars_to_creation_order()?;
    }
    Ok(())
}

/// The list of what `table`, a table of the module by value, says, the
/// table given back; `None`, and the table stays, when it is the caller's
/// (below `mark`) or the list would take no less.
///
/// # Safety
/// Where this gives a list, nothing reads `table` again.
unsafe fn listed<'a, T: Copy + Default + PartialEq>(
    table: &'a [T],
    mark: usize,
    arena: &Arena<'a>,
) -> Result<Option<Sparse<'a, T>>, PassError> {
    if arena.offset_above(mark, table.as_ptr() as *const u8).is_none() {
        return Ok(None);
    }
    let list = Sparse::of(table, arena).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    if list.is_some() {
        // SAFETY: the caller's promise; the list holds copies.
        unsafe { arena.give_back(table) };
    }
    Ok(list)
}

/// Whether the walk reads the module's nodes: to find the stores of a
/// write at a run-time index (aggregates.rs `write`), and what lies between
/// a structure's constructor and its copy (aggregate_select.rs `graft_of`).
/// [`Tx::slot_store`] asks the one of an [`Origin::IndexStore`], the other
/// of an [`Origin::Whole`]. Everything else reads them before the walk.
fn walk_reads_nodes(m: &Module<'_>) -> bool {
    m.origin.iter().any(|o| matches!(o, Origin::IndexStore | Origin::Whole { .. }))
}

/// What a value of the IR is in the NIR: a def and the lanes of it the IR
/// value's lanes are (a uniform read inside a vector reads it whole).
#[derive(Clone, Copy, Debug)]
struct Val {
    def: DefId,
    swz: [u8; 4],
}

impl Val {
    const NONE: Val = Val { def: DefId::NONE, swz: [0, 1, 2, 3] };
}

/// Where a value is made when not at its own place: in a matrix product
/// ([`mat_vec_chains`]), a grafted local ([`grafts`]), a constructor
/// ([`ctors`]) or a deferred right-hand side ([`defer_rhs`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Chain {
    No,
    /// A term, a column or the vector the root builds or reads again;
    /// nothing is made at its place.
    Inner,
    /// The last `ffma` of the product, of `n` columns; 0 for the read of a
    /// `v * m` (vec_mat.rs [`vec_mat::of_statements`]).
    Root(u8),
    /// A value of the right-hand side of a grafted local's store, made at
    /// the local's read (the value id of that read).
    Graft(u32),
    /// The store of a grafted local: not made.
    GraftStore,
    /// The read of a grafted local: its store's value, made here (the
    /// value id of the store).
    GraftRead(u32),
    /// The first store to a constructor's temporary that has a constant
    /// argument and another one ([`ctors`]): the constant lanes are stored
    /// first (of the local `l`).
    CtorFirst(u32),
    /// A constant argument's store to a constructor's temporary: stored with
    /// the other constant lanes, by [`Chain::CtorFirst`].
    CtorConst,
    /// A store to a constructor's temporary that GLSL makes after the
    /// statements of the constructor's later arguments ([`ctors`]): made
    /// with the constructor's last store `last`, in order; `first`: it is
    /// the [`Chain::CtorFirst`] of its local too.
    CtorLater {
        last: u32,
        first: bool,
    },
    /// A plain field's store of a structure constructor whose last field
    /// is a structure: GLSL assigns it after the last argument's
    /// statements, so it is made by the constructor's last store `last`
    /// (aggregates.rs [`aggregates::record_ctor_fields`]), its right-hand
    /// side with it.
    CtorTail(u32),
    /// A value of an assignment's right-hand side that the IR computes
    /// ahead of an earlier assignment, or of one that holds a matrix
    /// product: made at its own store (the value id of that store),
    /// [`defer_rhs`].
    Defer(u32),
    /// A grafted local's read in such a right-hand side: made at the store
    /// `store` as a [`Chain::GraftRead`] of the local's store `graft`.
    DeferGraft {
        graft: Id24,
        store: u32,
    },
    /// A value of the vector of a matrix product that is not a variable's
    /// read: made in the product's `mat_op_to_vec` assignment (the value
    /// id of the product's root), [`defer_rhs`].
    DeferVec(u32),
    /// A built-in or a look-up of the right-hand side of `store` that a call
    /// or a `?:` of the same expression follows: assigned to its
    /// `<name>_retval` where it is, read at the store ([`defer_rhs`]). Or
    /// one that a grafted right-hand side reads in a later block than its
    /// own, read at the local's read `store` ([`grafts`]).
    Kept {
        store: u32,
    },
    /// A value of a built-in's expansion whose body is built ([`calls`]):
    /// never made.
    Step,
    /// A value of argument `k` of the call whose result is `call`: made
    /// where the body reads the parameter, once for each read
    /// ([`Tx::remake`]).
    Arg {
        call: u32,
        k: u8,
    },
    /// The read of a run-time index into an array: made where the array
    /// is dereferenced, by the select whose last `Bcsel` is this value id
    /// (aggregates.rs [`aggregates::index_reads`]).
    Index(u32),
    /// A variable's read that the front end shares among the dot products
    /// of `v * m`: not made at its place, made again at each dot product
    /// (alu.rs `Tx::dot_read`); `now` while it is being made there.
    DotRead {
        now: bool,
    },
    /// A column of the 32-bit matrix of a lowered `v * m`: not made at
    /// its place; the matrix's `f2fmp` flattening is made before the
    /// vector, at the first dot product (alu.rs, locals.rs
    /// `Tx::dot_flatten`).
    DotColumn,
    /// A column's read before `m++` or `m--` of a whole matrix, which an
    /// assignment stores (locals.rs `post_step_value`): made at its place
    /// as `_post_incdec_tmp`'s copy, stored by [`Tx::matrix_store`].
    PostStep,
    /// A value nothing reads, or a store to a compiler temporary nothing
    /// reads: GLSL drops it ([`statements::dropped`]); never made.
    Dead,
    /// The initializer's store of a local nothing reads: GLSL's
    /// `assignment_tmp` of it alone remains ([`Tx::unread_init`]).
    InitTmp,
    /// The store of an assignment whose value is read: through an
    /// `assignment_tmp` ([`Tx::assign_tmp`]).
    AssignTmp,
    /// The read before `x++` or `x--` of its value: `_post_incdec_tmp =
    /// x` here, and each reader reads the temporary ([`Tx::post_copy`]).
    PostCopy,
    /// A read of a 16-bit variable by a 32-bit operation in an assignment
    /// GLSL's dead code removes: its `lowerp` statement alone is made
    /// ([`Tx::dead_lowerp`]).
    DeadLowerp,
    /// A [`Chain::DeadLowerp`] read that is a grafted local's only read
    /// (the value id of the local's store): do_dead_code_unlinked leaves
    /// the `lowerp = f2f32(var)` statement and do_tree_grafting, the next
    /// pass (glsl_parser_extras.cpp:2601-2602), moves the store's
    /// right-hand side into it ([`Tx::dead_lowerp_graft`]).
    DeadLowerpGraft(u32),
    /// The first dot product of a vector times a matrix: the whole
    /// product, made here (vec_mat.rs [`Tx::vec_mat`]).
    VecMat,
    /// The vector's read, a column's read, another dot or a lane's store
    /// of a vector times a matrix: made by its [`Chain::VecMat`].
    VecMatPart,
}

/// [`Tx::nested`] of a read whose right-hand side is made: nested no more.
const NOT_NESTED: u32 = u32::MAX;

struct Tx<'m, 's, 'r, 'a> {
    m: &'m Module<'a>,
    arena: &'r Arena<'a>,
    b: Builder<'s, 'r, 'a>,
    vals: &'a mut [Val],
    chain: &'a mut [Chain],
    /// Each IR value's readers.
    uses: &'a [u16],
    /// The `fneg` of a subtraction and the `frcp` of a division
    /// ([`operators`]): not made, their user reads their operand.
    absorbed: &'a [bool],
    /// What GLSL makes of the mins and maxes ([`minmax::trees`]).
    forms: ByValue<'a, minmax::Forms>,
    /// The `flattening_tmp` of each matrix product ([`Tx::mat_vec`]), and
    /// the `assignment_tmp` of each assignment whose value is read
    /// ([`Tx::assign_tmp`]).
    flat: ByValue<'a, VarId>,
    /// The first NIR instruction of each IR value's own tree, once made:
    /// where an operand's instructions start ([`Tx::alu`]).
    first: &'a mut [InstrId],
    /// The store whose right-hand side holds each matrix product's root
    /// (its value id) and the root's place in it, the order GLSL flattens
    /// the products in ([`defer_rhs`]).
    holder: ByValue<'a, (u32, u32)>,
    /// The read of a grafted local inside another grafted local's
    /// right-hand side ([`grafts`]): the read of that other local, where
    /// both right-hand sides are made, then [`NOT_NESTED`].
    nested: ByValue<'a, u32>,
    locals: &'a mut [VarId],
    uniforms: &'a mut [VarId],
    inputs: &'a mut [VarId],
    /// The link's attribute locations by the module's ([`shader_of_bound`]).
    bound: Option<&'a [Option<u8>]>,
    /// The bindings whose explicit levels are remapped ([`shader_of_keyed`]).
    mag_switch: u32,
    outputs: &'a mut [VarId],
    /// Each `const_temp` and its value, in the order made: their
    /// initializers are stored at the end ([`Tx::initializers`]).
    consts: AVec<'a, Const>,
    /// The `record_ctor` temporary of each structure constructor, by the
    /// value id of its assignment's first store (aggregates.rs).
    record_ctors: AVec<'a, (u32, VarId)>,
    /// The source's locals that have a constant initializer, and its value
    /// ([`glsl_const::initializer`]), last declared first.
    inits: &'a [(u32, [u32; 4])],
    /// The globals' constant initializers, in declaration order
    /// ([`statements::global_initializers`]).
    globals: &'a [(u32, [u32; 4])],
    /// Where each IR value stands in the `if` conditions
    /// ([`cf::cond_marks`]).
    conds: &'a [u8],
    /// How many of [`Tx::consts`] the global instructions read (made
    /// first): they are the inlined globals function's, stored after the
    /// globals' initializers (statements.rs).
    wrapper_consts: usize,
    /// The `const_temp`s of the global matrices' instructions (mat_ctor.rs
    /// [`Tx::global_matrix_instruction`]): the variable and its columns.
    mat_consts: AVec<'a, (VarId, [[u32; 4]; 4])>,
    /// The `const_temp`s of the matrix parameters' constant arguments
    /// (matrix_params.rs): the variable, its columns, its function.
    param_mat_consts: AVec<'a, (VarId, [[u32; 4]; 4], u32)>,
    /// The calls whose body is built ([`calls`]).
    calls: &'a [Call],
    /// The texture look-ups ([`tex::look_ups`]).
    looks: &'a [LookUp],
    /// The arguments that are statements at their own place
    /// ([`call::arguments_of_a_later_block`]).
    ahead: &'a [u32],
    /// The program's varyings ([`Placement::of`]).
    place: Option<Placement<'a>>,
    start: BlockId,
    /// The block the builder is in (cf.rs `Tx::enter`).
    block: BlockId,
    /// The source's locals of [`Tx::inits`], the block that starts the
    /// list of statements each is declared in and the instruction it is
    /// declared after there (none: at the block's start), for
    /// [`Tx::initializers`].
    decls: AVec<'a, (u32, BlockId, InstrId, u32)>,
    /// Each select made (cf.rs `Tx::select_if`) and its temporary.
    selected: AVec<'a, (u32, VarId)>,
    /// Each built-in call made as a statement of its own before the body
    /// of the call whose argument it is, and its `<name>_retval`
    /// (call.rs `Tx::retval_args`).
    retvals: AVec<'a, (u32, VarId)>,
    /// The calls whose arguments' statements are made already, at their
    /// own place ([`Tx::instr`]).
    argued: AVec<'a, u32>,
    /// The temporaries of the calls' first statements that are made already
    /// ([`builtins::first`], call.rs `Tx::first_statement`).
    firsts: AVec<'a, (u32, VarId)>,
    /// The `execute_flag` of each loop the walk is in that has one.
    flags: AVec<'a, VarId>,
    /// The last `store_deref` of an assignment: the next assignment's
    /// left-hand side goes after it.
    last_store: InstrId,
    /// Each statement of the IR made so far (cf.rs `Tx::walk`): its value
    /// id, its block and its first instruction, where a condition's
    /// `<name>_retval` statement goes ahead of the condition's statements
    /// the IR made after the call (cf.rs `Tx::cond_retval`).
    stmts: AVec<'a, (u32, BlockId, InstrId)>,
    /// The `lowerp` statements that are read (precision.rs `Tx::hoist`).
    lowerps: AVec<'a, precision::Lowerp>,
    /// The operands being made are a 16-bit operation's: a constant is
    /// made at 16 bits (precision.rs).
    half: bool,
    /// The function being made: 0 `main`, else a call's body plus one
    /// (user_calls.rs `Tx::call_body`).
    region: u32,
    /// Each local's part in a call (user_calls.rs).
    roles: &'a [user_calls::Role],
    /// `nir_lower_returns`' flag of `main` and of each call's body the walk
    /// is in, where one has it.
    ret_flags: AVec<'a, VarId>,
    /// [`Tx::initializers_of`]'s work tables, one for every function it
    /// declares (`main` and each call's body): the `const_temp` of each
    /// variable, and the order of the declarations. Kept here and made
    /// again in place, not allocated per call: a shader that inlines
    /// hundreds of calls held one table of all its variables per call
    /// (vars.rs).
    init_slots: AVec<'a, u32>,
    init_order: AVec<'a, u32>,
    /// The calls of `main` whose variables go to SSA as each is built
    /// (user_calls.rs `Tx::close_piece`).
    pieces: user_calls::Pieces<'a>,
}

/// A `const_temp` and the constant it is initialised with, and the
/// function it is made in (user_calls.rs `Tx::call_body`).
#[derive(Clone, Copy)]
struct Const {
    var: VarId,
    values: [u64; 4],
    n: u8,
    region: u32,
}

/// What the last translation of each stage (the vertex shader's, the
/// fragment shader's) held by value under its walk: the module's values,
/// the bytes of the tables of an entry each, and of the lists of some
/// ([`ByValue`]) with the rows of each: [`Tx::forms`], [`Tx::flat`],
/// [`Tx::holder`], [`Tx::nested`]. For the test that bounds the bytes
/// (tests/mali_snir_arena_values.rs).
#[cfg(any(test, feature = "host-test"))]
pub static VALUE_TABLES: [[core::sync::atomic::AtomicUsize; 7]; 2] =
    [const { [const { core::sync::atomic::AtomicUsize::new(0) }; 7] }; 2];

/// What the module of the last translation of each stage (the vertex
/// shader's, the fragment shader's) said of its values under the walk: the
/// values, then for the origins and for the splats the bytes of the table
/// (0: it went back) and the rows of the list and their bytes ([`listed`]).
/// For the test that bounds the bytes (tests/mali_snir_arena_origin.rs).
#[cfg(any(test, feature = "host-test"))]
pub static VALUE_ORIGINS: [[core::sync::atomic::AtomicUsize; 7]; 2] =
    [const { [const { core::sync::atomic::AtomicUsize::new(0) }; 7] }; 2];

/// The lanes of value `v`: the exact width where the front end recorded
/// one (`Module::lanes`), else its width table's.
fn width(m: &Module<'_>, v: ValueId) -> u8 {
    match m.origin_of(v) {
        /* a `?:`, which the IR's own tables have four lanes wide */
        Some(Origin::Select { lanes }) => lanes,
        _ => m.lanes_of(v).unwrap_or_else(|| m.comps_of(v)),
    }
}

/// Each value's readers.
fn count_uses(m: &Module<'_>, uses: &mut [u16]) {
    for op in m.instrs {
        op.for_each_src(|s| {
            if let Some(u) = uses.get_mut(s.val.0 as usize) {
                *u = u.saturating_add(1);
            }
        });
    }
}

/// The pass name of the translation's refusals.
pub const PASS: &str = "glsl_to_nir";

fn shape(what: &'static str) -> PassError {
    PassError::Refused { pass: PASS, shape: what }
}

impl<'a> Tx<'_, '_, '_, 'a> {
    /// The `flattening_tmp` or `assignment_tmp` of value `i`
    /// ([`Tx::flat`]), [`VarId::NONE`] when it has none yet.
    fn flat(&self, i: usize) -> VarId {
        self.flat.get(i).unwrap_or(VarId::NONE)
    }

    fn set_flat(&mut self, i: usize, tmp: VarId) -> Result<(), PassError> {
        self.flat.set(self.arena, i, tmp).map_err(|_| PassError::Mali(MaliError::OutOfScratch))
    }

    /// [`VALUE_TABLES`] and [`VALUE_ORIGINS`] of this translation.
    #[cfg(any(test, feature = "host-test"))]
    fn record_value_tables(&self) {
        let each = size_of_val(&*self.vals)
            + size_of_val(&*self.chain)
            + size_of_val(self.uses)
            + size_of_val(self.absorbed)
            + size_of_val(&*self.first)
            + size_of_val(self.conds);
        let some = self.forms.bytes() + self.flat.bytes() + self.holder.bytes() + self.nested.bytes();
        let rows =
            [self.forms.rows().len(), self.flat.rows().len(), self.holder.rows().len(), self.nested.rows().len()];
        let m = self.m;
        let stage = usize::from(m.stage == SHC_STAGE_FRAGMENT);
        let of = [self.vals.len(), each, some, rows[0], rows[1], rows[2], rows[3]];
        for (to, x) in VALUE_TABLES[stage].iter().zip(of) {
            to.store(x, core::sync::atomic::Ordering::Relaxed);
        }
        let (origins, splats) = (m.origin_list.rows(), m.splat_list.rows());
        let of = [
            m.instrs.len(),
            size_of_val(m.origin),
            origins.len(),
            size_of_val(origins),
            size_of_val(m.splat),
            splats.len(),
            size_of_val(splats),
        ];
        for (to, x) in VALUE_ORIGINS[stage].iter().zip(of) {
            to.store(x, core::sync::atomic::Ordering::Relaxed);
        }
    }

    /// The def the IR source `s` reads and the lanes of it, over `width`
    /// lanes, of which those of `read` are read (a constant is made of
    /// those).
    fn lanes(&mut self, s: Src, width: u8, read: u8) -> Result<(DefId, [u8; 4]), PassError> {
        let n = (0..width as usize).filter(|&i| read >> i & 1 != 0).map(|i| s.swizzle[i] + 1).max().unwrap_or(1);
        let v = self.value(s.val, n)?;
        let mut swz = [0u8; 4];
        for (i, l) in swz.iter_mut().enumerate().take(width as usize) {
            *l = v.swz[s.swizzle[i] as usize & 3];
        }
        Ok((v.def, swz))
    }

    /// The ALU source of the IR source `s` read over `width` lanes. A
    /// scalar is read as nir_build_alu broadcasts it (nir_builder.c:115-
    /// 120); a vector read whole is the def itself; any other read is
    /// GLSL's `ir_swizzle`, a `mov` (glsl_to_nir.cpp:2623-2628). A read of
    /// one lane into every lane is what the source wrote (the splat table,
    /// ir.rs `Splat`): a scalar operand, the swizzle of its lane read
    /// broadcast (`v * a.x`); a constructor of one scalar or a swizzle
    /// naming the lane again, a vector ([`Tx::rhs`]).
    fn src(&mut self, s: Src, width: u8) -> Result<AluSrc, PassError> {
        let (def, swz) = self.lanes(s, width, (1 << width) - 1)?;
        let comps = self.b.sh.def(def).comps;
        let broadcast = width > 1 && (comps == 1 || swz[..width as usize].iter().all(|&l| l == swz[0]));
        if broadcast && !int_bool::is_konst(self.m, s.val) {
            match self.splat(s.val) {
                Some(Splat::Scalar) => {}
                /* a chain's lane read as a scalar operand: its own mov,
                 * then nir_build_alu's broadcast (below) */
                Some(x @ Splat::Chain { .. }) if x.chain_form() == Splat::Scalar => {}
                Some(Splat::Ctor | Splat::Swizzle) => {
                    return Ok(AluSrc::from(self.rhs(s.val, def, &swz[..width as usize])?))
                }
                Some(Splat::Chain { .. }) => {
                    return Err(shape(
                        "a swizzle of a swizzle read in one lane into several (the chain's record keeps no other \
                         form: not built)",
                    ))
                }
                _ => {
                    return Err(shape(
                        "a value read in one lane into several (s or vecN(s): the IR does not tell them apart)",
                    ))
                }
            }
        }
        if comps == 1 {
            return Ok(AluSrc::swz(def, &[0; 4][..width as usize]));
        }
        if comps == width && (0..width as usize).all(|i| swz[i] as usize == i) {
            return Ok(AluSrc::from(def));
        }
        if width > 1 && swz[..width as usize].iter().all(|&l| l == swz[0]) {
            let x = self.operand_swizzle(s.val, AluSrc::swz(def, &swz[..1]), 1)?;
            return Ok(AluSrc::swz(x, &[0; 4][..width as usize]));
        }
        let x = self.operand_swizzle(s.val, AluSrc::swz(def, &swz[..width as usize]), width)?;
        Ok(AluSrc::from(x))
    }

    /// The swizzle of an operand, made where glsl_to_nir makes it: right
    /// after the operand's own instructions, before the next operand's
    /// (it visits an expression's operands one whole subtree at a time,
    /// the `ir_swizzle` on top of its subtree). An IR value read once is
    /// one operand's subtree, ending at its def; a value read more than
    /// once is swizzled where it is read.
    fn operand_swizzle(&mut self, v: ValueId, s: AluSrc, comps: u8) -> Result<DefId, PassError> {
        if self.uses.get(v.0 as usize) != Some(&1) || int_bool::is_konst(self.m, v) {
            return self.swizzle(s, comps);
        }
        let at = Cursor::AfterInstr(self.b.sh.def_instr(s.def));
        Ok(self.at(at, |t| t.swizzle(s, comps))?.0)
    }

    /// The NIR of value `v`: made already, or, for a constant, a read of
    /// a `const_temp` of its first `n` lanes made now (glsl_to_nir.cpp
    /// :2833-2847 makes each `ir_constant` a variable with a constant
    /// initializer and reads it through a deref;
    /// nir_lower_variable_initializers.c:68-96 stores the initializers at the
    /// top of main, in the order of the variables). The front end makes one
    /// constant of equal literals; GLSL has one `ir_constant` per literal,
    /// so each read is a `const_temp` of its own.
    fn value(&mut self, v: ValueId, n: u8) -> Result<Val, PassError> {
        let i = v.0 as usize;
        let have = *self.vals.get(i).ok_or(shape("a source after its user"))?;
        if !have.def.is_none() {
            return Ok(have);
        }
        /* `x++`'s value: a read of its copy where it is read (statements.rs) */
        if self.chain[i] == Chain::PostCopy {
            return self.post_copy_read(v);
        }
        /* a built-in constant's variable (builtin_consts.rs) */
        if let Some(k) = builtin_consts::builtin_constant(self.m, v)? {
            return self.builtin_constant_read(v, k, n);
        }
        /* a float, an int or a bool constant (int_bool.rs) */
        let Some((base, _, mut values)) = int_bool::konst(self.m, v) else {
            return Err(shape("a source not made before its user"));
        };
        /* a folded constructor's vector `ir_constant`, read whole and
         * swizzled (statements.rs `whole_constant`) */
        let whole = statements::whole_constant(self.m, v);
        let n = match whole {
            Some(w) => w.max(n).clamp(1, 4),
            None => n.clamp(1, 4),
        };
        if n == 1 && cf::vector_constant(self.m, v) {
            return Err(shape(
                "a vector constant read in one lane (Mesa reads a constructor of constants whole and swizzles it; \
                 #11251 J2)",
            ));
        }
        let def = self.constant_read(base, &mut values[..n as usize])?;
        /* read through two swizzles of it: the inner `mov` (statements.rs
         * `inner_swizzle`) */
        if whole.is_some() {
            return self.inner_swizzle(v, Val { def, swz: [0, 1, 2, 3] });
        }
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }

    /// A read of a `const_temp` of `values`, a float's its fp16 value in a
    /// lowered tree (precision.rs).
    fn constant_read(&mut self, base: BaseType, values: &mut [u64]) -> Result<DefId, PassError> {
        let base = if self.half && base == BaseType::Float {
            Self::half_constant(values);
            BaseType::Float16
        } else {
            base
        };
        let var = self.const_temp(base, values)?;
        let deref = self.b.deref_var(var)?;
        self.load_deref(deref, values.len() as u8)
    }

    /// Build with `f` at `at`, then go on where the builder was (after what
    /// `f` made when that was the same place). The last instruction made.
    fn at<R>(
        &mut self,
        at: Cursor,
        f: impl FnOnce(&mut Self) -> Result<R, PassError>,
    ) -> Result<(R, InstrId), PassError> {
        let was = self.b.cursor;
        self.b.cursor = at;
        let r = f(self)?;
        let Cursor::AfterInstr(last) = self.b.cursor else { return Err(shape("nothing built")) };
        self.b.cursor = if was == at { self.b.cursor } else { was };
        Ok((r, last))
    }

    /// The instruction before `at`, [`InstrId::NONE`] at the block's top:
    /// with [`Tx::made_since`], the first instruction built at `at`.
    fn mark(&self, at: Cursor) -> InstrId {
        match at {
            Cursor::AfterInstr(i) => i,
            Cursor::BeforeInstr(i) => self.b.sh.instr_prev(i),
            _ => InstrId::NONE,
        }
    }

    /// Nothing is made between the start `at` of the statement and `was`,
    /// where the walk is: the walk then goes on where the statements made
    /// at `at` end, in another block when an `if` is among them. The end of
    /// a block is the place after its last instruction by another name.
    fn same_place(&self, was: Cursor, at: Cursor) -> bool {
        let before = |c: Cursor| match c {
            Cursor::AfterBlock(b) => self.b.sh.block_last_instr(b),
            c => self.mark(c),
        };
        before(was) == before(at)
    }

    fn made_since(&self, mark: InstrId) -> InstrId {
        if mark.is_none() {
            self.b.sh.block_first_instr(self.block)
        } else {
            self.b.sh.instr_next(mark)
        }
    }

    /// `nir_swizzle` (nir_builder.h:780-797) of `s` over `comps` lanes.
    fn swizzle(&mut self, s: AluSrc, comps: u8) -> Result<DefId, PassError> {
        Ok(nir_builder::swizzle(&mut self.b, s.def, &s.swizzle[..comps as usize])?)
    }

    /// How the source reads `v` in one lane into several, where GLSL's
    /// passes make it so too (minmax.rs).
    fn splat(&self, v: ValueId) -> Option<Splat> {
        match self.forms.get(v.0 as usize) {
            Some(minmax::Forms::Lane { root: false, .. }) => Some(Splat::Scalar),
            Some(minmax::Forms::Lane { root: true, .. }) => Some(Splat::Swizzle),
            _ => self.m.splat_of(v),
        }
    }

    /// The value of `v` (of def `def`) as the vector of `lanes` the
    /// source wrote: GLSL's `ir_swizzle`, a `mov` placed as
    /// [`Tx::operand_swizzle`] places it. One lane named into several is
    /// the splat table's form (ir.rs `Splat`): a swizzle that names it
    /// again is that one `mov`; a constructor of one scalar
    /// (ast_function.cpp:1526-1530) a `mov` of the scalar to the width, of
    /// the scalar's own swizzle when it is a lane of a vector. A constant is
    /// made as wide as it is read; any other read of one lane into several
    /// is refused.
    fn rhs(&mut self, v: ValueId, def: DefId, lanes: &[u8]) -> Result<DefId, PassError> {
        let n = lanes.len() as u8;
        let comps = self.b.sh.def(def).comps;
        let one = n > 1 && lanes.iter().all(|&l| l == lanes[0]);
        if one && !int_bool::is_konst(self.m, v) {
            match self.splat(v) {
                Some(Splat::Swizzle) => {}
                Some(Splat::Ctor) => {
                    let x = if comps == 1 { def } else { self.operand_swizzle(v, AluSrc::swz(def, &lanes[..1]), 1)? };
                    if self.uses.get(v.0 as usize) != Some(&1) {
                        return self.swizzle(AluSrc::swz(x, &[0; 4][..n as usize]), n);
                    }
                    let at = Cursor::AfterInstr(self.b.sh.def_instr(x));
                    return Ok(self.at(at, |t| t.swizzle(AluSrc::swz(x, &[0; 4][..n as usize]), n))?.0);
                }
                _ => {
                    return Err(shape(
                        "a value read in one lane into several (s or vecN(s): the IR does not tell them apart)",
                    ))
                }
            }
        }
        self.operand_swizzle(v, AluSrc::swz(def, lanes), n)
    }

    fn store_deref(&mut self, deref: DefId, value: DefId, comps: u8, mask: u8) -> Result<(), PassError> {
        self.b.intrinsic(
            NirIntrinsic::StoreDeref,
            comps,
            32,
            &[deref, value],
            &[Ix::Set(NirIndex::WriteMask, i32::from(mask)), Ix::Set(NirIndex::Access, 0)],
        )?;
        Ok(())
    }

    fn load_deref(&mut self, deref: DefId, comps: u8) -> Result<DefId, PassError> {
        let bits = self.deref_bits(deref);
        Ok(self.b.intrinsic(NirIntrinsic::LoadDeref, comps, bits, &[deref], &[Ix::Set(NirIndex::Access, 0)])?)
    }
}
