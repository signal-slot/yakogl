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
//! - GLSL's opt_algebraic makes `min(max(x, 0.0), 1.0)` and `max(min(x,
//!   1.0), 0.0)` a saturate ([`saturates`]); its other rules on a min of a
//!   max with constants are refused.
//! - Refused: a variable read once for
//!   several users (a built-in's expansion, which Mesa inlines with a read
//!   per use), a local stored whole with a constant other than by its
//!   declaration, or never read ([`named_locals`]).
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
//! - `Origin::IncDec`: `++` and `--`, refused by name: GLSL adds a scalar
//!   `1.0` where the IR has a vector constant, and copies the old value
//!   of a post form read as a value.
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
//! Not modelled: the order of the variables' declarations (Mesa declares
//! the source's locals first, last to first, ast_to_hir.cpp:6090-6096).
//! It shows only in the `decl_var` lines, which the comparison with Mesa
//! drops (the note's section 7.2), and no pass of section 5 reads it.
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
    AluOp, InstrId as IrInstr, IoKind, IoSlot, Module, Node, Op, Origin, Splat, Src, ValueId,
};
use crate::shaderc::SHC_STAGE_FRAGMENT;

use super::super::{glsl, MaliError};
use super::builtins::{self, Body, Site};
use super::glsl_const;
use super::link_varyings::{self, Placement};
use super::scope::{self, Link};
use super::{
    fp, mode, nir_builder, AluSrc, BaseType, BlockId, Builder, Cursor, DefId, DerefType, InstrId, Ix, Kind, NirIndex,
    NirIntrinsic, NirOp, PassError, Shader, Stage, Type, Var, VarId,
};
use crate::shaderc::online::arena::AVec;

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
pub fn shader_of<'r, 'a>(
    m: &Module<'a>,
    partner: Option<&Module<'_>>,
    link: &Link,
    fp16: &dyn Fn(&str) -> bool,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    scope::owns(m, link, fp16)?;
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
    /* what ast_to_hir evaluates, before the GLSL passes as in Mesa */
    let folded = glsl_const::fold(m, arena)?;
    let m = folded.as_ref().unwrap_or(m);
    /* before the GLSL passes, which read the table too */
    origins(m)?;
    glsl_const::reassociation(m, glsl_const::evaluate(m, arena)?)?;
    /* in the class every float is highp: a fragment shader is a highp one */
    let rw = glsl::passes_nir(m, m.stage == SHC_STAGE_FRAGMENT, fp16, arena)?;
    /* passes_nir renumbers nothing and keeps each value's width (a
     * rebalanced tree is of one type, a swapped constant moves only
     * within one width), so the exact widths still hold */
    let rewritten = rw.map(|(instrs, shape)| Module { lanes: m.lanes, ..shape.module(instrs, m) });
    translate(rewritten.as_ref().unwrap_or(m), place, arena)
}

/// The translation alone, of a module in the class; `place` the program's
/// varyings ([`Placement::of`]), None for a stage that uses none.
pub fn translate<'r, 'a>(
    m: &Module<'a>,
    place: Option<Placement<'a>>,
    arena: &'r Arena<'a>,
) -> Result<Shader<'r, 'a>, PassError> {
    let stage = if m.stage == SHC_STAGE_FRAGMENT { Stage::Fragment } else { Stage::Vertex };
    let mut sh = Shader::new(arena, stage)?;
    let n = m.instrs.len();
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let vals = arena.alloc_filled(n, Val::NONE).map_err(oom)?;
    let uses = arena.alloc_filled(n, 0u16).map_err(oom)?;
    let chain = arena.alloc_filled(n, Chain::No).map_err(oom)?;
    let flat = arena.alloc_filled(n, VarId::NONE).map_err(oom)?;
    let first = arena.alloc_filled(n, InstrId::NONE).map_err(oom)?;
    let holder = arena.alloc_filled(n, (NO_HOLDER, 0u32)).map_err(oom)?;
    let locals = arena.alloc_filled(m.locals.len(), VarId::NONE).map_err(oom)?;
    let uniforms = arena.alloc_filled(m.uniforms.len(), VarId::NONE).map_err(oom)?;
    let inputs = arena.alloc_filled(m.inputs.len(), VarId::NONE).map_err(oom)?;
    let outputs = arena.alloc_filled(m.outputs.len(), VarId::NONE).map_err(oom)?;
    let absorbed = arena.alloc_filled(n, false).map_err(oom)?;
    let sat = arena.alloc_filled(n, Sat::No).map_err(oom)?;
    origins(m)?;
    count_uses(m, uses);
    let mut call_list = AVec::new();
    calls(m, uses, chain, arena, &mut call_list)?;
    let call_list: &'a [Call] = call_list.into_slice();
    operators(m, uses, absorbed)?;
    named_locals(m)?;
    mat_vec_chains(m, uses, chain);
    grafts(m, uses, chain, call_list)?;
    ctors(m, chain);
    defer_rhs(m, uses, chain, holder)?;
    saturates(m, uses, chain, call_list, sat)?;
    /* the constant initializers of the source's locals, last declared
     * first ([`Tx::initializers`]) */
    let k = glsl_const::evaluate(m, arena)?;
    let mut inits = AVec::new();
    for i in (0..n).rev() {
        let v = ValueId(i as u32);
        let (Some(Origin::Init { .. }), Op::StoreLocal { local, .. }) = (m.origin_of(v), m.instrs[i]) else { continue };
        if let Some(b) = glsl_const::initializer(m, k, v)? {
            inits.push(arena, (local.0, b)).map_err(oom)?;
        }
    }
    inits.as_mut_slice().sort_unstable_by_key(|x: &(u32, [u32; 4])| core::cmp::Reverse(x.0));
    let inits: &'a [(u32, [u32; 4])] = inits.into_slice();
    let at = sh.after_impl();
    {
        let start = sh.start_block();
        let b = Builder::at(&mut sh, at);
        let mut t = Tx {
            m,
            arena,
            b,
            vals,
            chain,
            uses,
            absorbed,
            sat,
            flat,
            first,
            holder,
            locals,
            uniforms,
            inputs,
            outputs,
            consts: AVec::new(),
            inits,
            calls: call_list,
            place,
            start,
            last_store: InstrId::NONE,
        };
        for node in m.nodes_of(m.body) {
            match *node {
                Node::Instr(id) => t.instr(ValueId(id.0))?,
                /* the last node of main (scope::owns): nir_lower_returns */
                Node::Return => {}
                /* M4; a `Node::Loop` will carry its `do_while` to
                 * `CfKind::Loop` (glsl_to_nir.cpp:793; the note's 4.7) */
                _ => return Err(shape("control flow")),
            }
        }
        t.initializers()?;
    }
    Ok(sh)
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
    /// The last `ffma` of the product, of `n` columns.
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
    /// A value of an assignment's right-hand side that the IR computes
    /// ahead of an earlier assignment, or of one that holds a matrix
    /// product: made at its own store (the value id of that store),
    /// [`defer_rhs`].
    Defer(u32),
    /// A grafted local's read in such a right-hand side: made at the store
    /// `store` as a [`Chain::GraftRead`] of the local's store `graft`.
    DeferGraft {
        graft: u32,
        store: u32,
    },
    /// A value of the vector of a matrix product that is not a variable's
    /// read: made in the product's `mat_op_to_vec` assignment (the value
    /// id of the product's root), [`defer_rhs`].
    DeferVec(u32),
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
}

/// [`Tx::holder`] of a value that is no matrix product's root.
const NO_HOLDER: u32 = u32::MAX;

/// A value's part in a saturate GLSL's opt_algebraic makes of a min of a
/// max ([`saturates`]).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sat {
    No,
    /// The inner `min` or `max`: not made.
    Inner,
    /// The outer one: `fsat` of this source (the inner one's operand).
    Root(Src),
}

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
    /// The saturates GLSL makes ([`saturates`]).
    sat: &'a [Sat],
    /// The `flattening_tmp` of each matrix product ([`Tx::mat_vec`]).
    flat: &'a mut [VarId],
    /// The first NIR instruction of each IR value's own tree, once made:
    /// where an operand's instructions start ([`Tx::alu`]).
    first: &'a mut [InstrId],
    /// The store whose right-hand side holds each matrix product's root
    /// (its value id, or [`NO_HOLDER`]) and the root's place in it, the
    /// order GLSL flattens the products in ([`defer_rhs`]).
    holder: &'a mut [(u32, u32)],
    locals: &'a mut [VarId],
    uniforms: &'a mut [VarId],
    inputs: &'a mut [VarId],
    outputs: &'a mut [VarId],
    /// Each `const_temp` and its value, in the order made: their
    /// initializers are stored at the end ([`Tx::initializers`]).
    consts: AVec<'a, Const>,
    /// The source's locals that have a constant initializer, and its value
    /// ([`glsl_const::initializer`]), last declared first.
    inits: &'a [(u32, [u32; 4])],
    /// The calls whose body is built ([`calls`]).
    calls: &'a [Call],
    /// The program's varyings ([`Placement::of`]).
    place: Option<Placement<'a>>,
    start: BlockId,
    /// The last `store_deref` of an assignment: the next assignment's
    /// left-hand side goes after it.
    last_store: InstrId,
}

/// A `const_temp` and the constant it is initialised with.
#[derive(Clone, Copy)]
struct Const {
    var: VarId,
    values: [u64; 4],
    n: u8,
}

/// How many lanes of its sources an operation of `comps` lanes reads.
fn src_width(a: AluOp, comps: u8) -> u8 {
    match a {
        AluOp::Fdot2 => 2,
        AluOp::Fdot3 => 3,
        AluOp::Fdot4 => 4,
        _ => comps,
    }
}

/// The lanes of value `v`: the exact width where the front end recorded
/// one (`Module::lanes`), else its width table's.
fn width(m: &Module<'_>, v: ValueId) -> u8 {
    m.lanes_of(v).unwrap_or_else(|| m.comps_of(v))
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

/// The built-ins whose front-end expansion is one opcode, the opcode of
/// Mesa's body (builtin_functions.cpp: `sin(x)` is `ir_unop_sin`, ...),
/// which glsl_to_nir makes as this translation does. A one-lane `dot` is
/// an `fmul` in both (`_dot`, and builtin_call.rs `dot_of`).
pub(super) const ONE_OPCODE: &[&str] = &[
    "sin",
    "cos",
    "exp2",
    "log2",
    "sqrt",
    "inversesqrt",
    "abs",
    "sign",
    "floor",
    "ceil",
    "fract",
    "min",
    "max",
    "dot",
];

/// The built-ins whose Mesa body builtins.rs builds ([`builtins::plan`]
/// takes the overloads).
const BODIES: &[&str] = &["normalize", "length", "reflect", "mix", "smoothstep", "pow", "cross", "clamp"];

/// The module has its origin table, and no call to a built-in whose Mesa
/// body the translation does not build, refused by the built-in's name:
/// its result's value in the table.
fn origins(m: &Module<'_>) -> Result<(), PassError> {
    if m.origin.len() != m.instrs.len() || m.splat.len() != m.instrs.len() {
        return Err(shape("no origin table (the front end did not record it, or a pass rebuilt the module)"));
    }
    for o in m.origin {
        let Origin::Builtin { id, args } = *o else { continue };
        let name = builtin_call::builtin_name(id).unwrap_or("");
        if ONE_OPCODE.contains(&name) {
            continue;
        }
        /* ast_function.cpp:656-665: GLSL evaluates the call, whatever its
         * body */
        let srcs = m.origin_args_of(args);
        if !srcs.is_empty() && srcs.iter().all(|a| constant_expr(m, a.val, 0)) {
            return Err(shape(CONSTANT_CALL));
        }
        if !BODIES.contains(&name) {
            return Err(shape(builtin_shape(name)));
        }
    }
    Ok(())
}

/// The refusal of a call of constant arguments alone: GLSL evaluates it
/// (ast_function.cpp:656-665), which [`glsl_const::fold`] does before the
/// translation ([`shader_of`]); a module it did not see is refused.
const CONSTANT_CALL: &str = "a call of constant arguments alone (GLSL evaluates it; glsl_const::fold did not run)";

/// A call whose body is built ([`calls`]): its result `r`, the body, the
/// result's width, its arguments in `Module::origin_args` and the GLSL
/// width of each.
#[derive(Clone, Copy, Debug)]
struct Call {
    r: u32,
    body: Body,
    width: u8,
    args: (u32, u8),
    widths: [u8; 4],
}

/// The value `v` and what it is made of is constants alone.
fn constant_expr(m: &Module<'_>, v: ValueId, depth: u32) -> bool {
    match m.def(v) {
        Some(Op::ConstF32(_)) => true,
        Some(&Op::Alu(a, s)) if depth < 16 => s[..a.arity()].iter().all(|x| constant_expr(m, x.val, depth + 1)),
        _ => false,
    }
}

/// The calls of [`BODIES`]: each one's body planned (builtins.rs
/// [`builtins::plan`]), its expansion's values marked [`Chain::Step`]
/// (never made), the values of its arguments [`Chain::Arg`] (made where
/// the body reads them), and `uses` as Mesa has them: an argument read
/// once by each copy, the expansion's reads gone. In value order, so a
/// call inside another's argument is planned first.
fn calls<'a>(
    m: &Module<'_>,
    uses: &mut [u16],
    chain: &mut [Chain],
    arena: &Arena<'a>,
    out: &mut AVec<'a, Call>,
) -> Result<(), PassError> {
    let is_const = |v: ValueId| matches!(m.def(v), Some(Op::ConstF32(_)));
    for i in 0..m.instrs.len() {
        let Some(Origin::Builtin { id, args }) = m.origin_of(ValueId(i as u32)) else { continue };
        let name = builtin_call::builtin_name(id).unwrap_or("");
        if ONE_OPCODE.contains(&name) {
            continue;
        }
        let srcs = m.origin_args_of(args);
        if srcs.is_empty() || srcs.len() > 4 || srcs.len() != usize::from(args.1) {
            return Err(shape(builtin_shape(name)));
        }
        /* ast_function.cpp:656-665: GLSL evaluates the call */
        if srcs.iter().all(|a| constant_expr(m, a.val, 0)) {
            return Err(shape(CONSTANT_CALL));
        }
        let Some(width) = m.lanes_of(ValueId(i as u32)).filter(|w| (1..=4).contains(w)) else {
            return Err(shape("a built-in's result of no known width"));
        };
        let Some(&Op::Alu(ra, rs)) = m.def(ValueId(i as u32)) else {
            return Err(shape("a built-in's result that is no operation of its expansion"));
        };
        /* the expansion: the Step values the result is made of, down to
         * the arguments and constants */
        let mut steps = [0u32; 64];
        let mut n = 0;
        let mut stack = [ValueId(0); 64];
        let mut sp = 0;
        for x in &rs[..ra.arity()] {
            stack[sp] = x.val;
            sp += 1;
        }
        let mut dot = 0u8;
        while sp > 0 {
            sp -= 1;
            let v = stack[sp];
            if srcs.iter().any(|a| a.val == v) || is_const(v) || steps[..n].contains(&v.0) {
                continue;
            }
            if m.origin_of(v) != Some(Origin::Step) {
                return Err(shape("a built-in's expansion that reads a value other than its arguments"));
            }
            let Some(&Op::Alu(a, s)) = m.def(v) else {
                return Err(shape("a built-in's expansion that reads a value other than its arguments"));
            };
            dot = match a {
                AluOp::Fdot2 => 2,
                AluOp::Fdot3 => 3,
                AluOp::Fdot4 => 4,
                _ => dot,
            };
            if n == steps.len() || sp + 3 > stack.len() {
                return Err(shape("a built-in's expansion of more than 64 values"));
            }
            steps[n] = v.0;
            n += 1;
            for x in &s[..a.arity()] {
                stack[sp] = x.val;
                sp += 1;
            }
        }
        /* the GLSL width of each argument: a vector one is the call's
         * (length's, its dot product's); a float one is read in one lane
         * into every lane, a scalar operand in the splat table (a constant:
         * by its swizzle) */
        let gw = if name == "length" { dot } else { width };
        let mut plan_args = [builtins::Arg { width: 0, konst: None, product: false, minmax: false }; 4];
        let mut widths = [0u8; 4];
        for (k, a) in srcs.iter().enumerate() {
            let lanes = &a.swizzle[..usize::from(gw.clamp(1, 4))];
            let one = lanes.iter().all(|&c| c == lanes[0]);
            let scalar = gw == 1 || (one && (is_const(a.val) || m.splat_of(a.val) == Some(Splat::Scalar)));
            let w = if scalar { 1 } else { gw };
            let konst = match m.def(a.val) {
                Some(&Op::ConstF32(bits)) => {
                    let mut f = [0f32; 4];
                    for (c, x) in f.iter_mut().enumerate().take(usize::from(w)) {
                        *x = f32::from_bits(bits[a.swizzle[c] as usize & 3]);
                    }
                    Some(f)
                }
                _ => None,
            };
            let (product, minmax) = match m.def(a.val) {
                Some(&Op::Alu(AluOp::Fmul, _)) => (m.origin_of(a.val) == Some(Origin::Plain), false),
                Some(&Op::Alu(AluOp::Fmin | AluOp::Fmax, _)) => (false, true),
                _ => (false, false),
            };
            plan_args[k] = builtins::Arg { width: w, konst, product, minmax };
            widths[k] = w;
        }
        /* read by a GLSL product of a constant (`c * normalize(x)`) */
        let scaled = (0..m.instrs.len()).any(|j| match m.instrs[j] {
            Op::Alu(AluOp::Fmul, s) => {
                m.origin_of(ValueId(j as u32)) == Some(Origin::Plain)
                    && (0..2).any(|k| s[k].val.0 as usize == i && is_const(s[1 - k].val))
            }
            _ => false,
        });
        let body = builtins::plan(name, width, &plan_args[..srcs.len()], scaled).map_err(shape)?;
        /* the expansion's reads are gone; its values have no other reader */
        let mut drop = |s: &[Src]| {
            for x in s {
                if let Some(u) = uses.get_mut(x.val.0 as usize) {
                    *u = u.saturating_sub(1);
                }
            }
        };
        drop(&rs[..ra.arity()]);
        for &v in &steps[..n] {
            if let Some(&Op::Alu(a, s)) = m.def(ValueId(v)) {
                drop(&s[..a.arity()]);
            }
        }
        for &v in &steps[..n] {
            if uses[v as usize] != 0 {
                return Err(shape("a value of a built-in's expansion read outside the call"));
            }
            chain[v as usize] = Chain::Step;
        }
        /* each copy of an argument reads it once (a value passed twice is
         * one) */
        for (k, a) in srcs.iter().enumerate() {
            if is_const(a.val) || chain[a.val.0 as usize] == (Chain::Arg { call: i as u32, k: k as u8 }) {
                continue;
            }
            if srcs[..k].iter().any(|b| b.val == a.val) {
                continue;
            }
            if uses[a.val.0 as usize] != 0 {
                return Err(shape("an argument of a built-in read outside the call"));
            }
            uses[a.val.0 as usize] = 1;
            mark_arg(m, uses, chain, out.as_slice(), a.val, i as u32, k as u8)?;
        }
        out.push(arena, Call { r: i as u32, body, width, args, widths })
            .map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
    }
    Ok(())
}

/// Mark the values of argument `k` of the call at `call`, from `v` down:
/// [`Chain::Arg`]. A call inside it keeps its own arguments (planned
/// before, [`calls`]); a value of it read elsewhere too is refused (GLSL's
/// argument is a tree, copied whole).
fn mark_arg(
    m: &Module<'_>,
    uses: &[u16],
    chain: &mut [Chain],
    done: &[Call],
    v: ValueId,
    call: u32,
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
            return Err(shape("a built-in's argument inside another construct (a matrix product or a call)"));
        }
        chain[i] = Chain::Arg { call, k };
        if done.iter().any(|c| c.r == w.0) {
            continue;
        }
        let Some(&Op::Alu(a, s)) = m.def(w) else { continue };
        for x in &s[..a.arity()] {
            if matches!(m.def(x.val), Some(Op::ConstF32(_))) {
                continue;
            }
            if uses[x.val.0 as usize] != 1 {
                return Err(shape("a built-in's argument with a shared value"));
            }
            if sp == stack.len() {
                return Err(shape("a built-in's argument of more than 64 values"));
            }
            stack[sp] = x.val;
            sp += 1;
        }
    }
    Ok(())
}

/// The refusal of a call to the built-in `name` whose body is not built.
fn builtin_shape(name: &str) -> &'static str {
    macro_rules! named {
        ($($n:literal),* $(,)?) => {
            match name {
                $($n => concat!("a call to ", $n, " (Mesa's body is not translated yet, S10c)"),)*
                _ => "a call to a built-in outside GLSL ES 1.00's float library (S10c)",
            }
        };
    }
    named!(
        "radians",
        "degrees",
        "tan",
        "asin",
        "acos",
        "atan",
        "pow",
        "exp",
        "log",
        "mod",
        "clamp",
        "mix",
        "step",
        "smoothstep",
        "length",
        "distance",
        "cross",
        "normalize",
        "faceforward",
        "reflect",
        "refract",
        "matrixCompMult",
        "lessThan",
        "lessThanEqual",
        "greaterThan",
        "greaterThanEqual",
        "equal",
        "notEqual",
        "any",
        "all",
        "not",
        "dFdx",
        "dFdy",
        "fwidth",
        "texture2D",
        "texture2DProj",
        "texture2DLod",
        "texture2DProjLod",
        "textureCube",
        "textureCubeLod",
    )
}

/// The operations the origin table says the front end lowered: the `fneg`
/// of a subtraction and the `frcp` of a division, each read by that
/// operation alone, are absorbed (their user reads their operand,
/// [`through`]).
fn operators(m: &Module<'_>, uses: &[u16], absorbed: &mut [bool]) -> Result<(), PassError> {
    for (i, op) in m.instrs.iter().enumerate() {
        let inner = match (m.origin_of(ValueId(i as u32)), *op) {
            (Some(Origin::Sub), Op::Alu(AluOp::Fadd, s)) => (s[1], AluOp::Fneg),
            (Some(Origin::Div { literal: None }), Op::Alu(AluOp::Fmul, s)) => (s[1], AluOp::Frcp),
            (Some(Origin::Sub | Origin::Div { literal: None }), _) => {
                return Err(shape("a subtraction or division of another form than the front end's"))
            }
            _ => continue,
        };
        let (s, want) = inner;
        let k = s.val.0 as usize;
        if !matches!(m.def(s.val), Some(&Op::Alu(a, _)) if a == want) || uses.get(k) != Some(&1) {
            return Err(shape("a subtraction or division whose negation or reciprocal is shared"));
        }
        absorbed[k] = true;
    }
    Ok(())
}

/// The source `s`, which reads an absorbed `fneg` or `frcp` ([`operators`]),
/// as a read of that operation's own operand.
fn through(m: &Module<'_>, s: Src) -> Src {
    let Some(&Op::Alu(_, [x, ..])) = m.def(s.val) else { return s };
    Src { val: x.val, swizzle: s.swizzle.map(|c| x.swizzle[c as usize & 3]) }
}

/// What GLSL does to a variable of the source that the IR does not keep,
/// refused by name:
///
/// - A declaration's initializer that is a constant expression becomes the
///   variable's constant initializer (ast_to_hir.cpp:4904), stored at the
///   top of main by nir_lower_variable_initializers, beside the
///   assignment ([`Tx::initializers`]); `x = 1.0;` is the assignment
///   alone. The origin table tells the initializer (`Origin::Init`); a
///   store of a constant it does not call one (an assignment, a global's
///   initializer) is refused.
/// - A local that is never read loses its assignments and its declaration
///   (`do_dead_code_unlinked`, opt_dead_code.cpp:167, through
///   `do_dead_code` :46); the IR keeps the stores.
fn named_locals(m: &Module<'_>) -> Result<(), PassError> {
    for (l, d) in m.locals.iter().enumerate() {
        if d.name.is_empty() {
            continue;
        }
        let full = (1u8 << d.ty.comps.clamp(1, 4)) - 1;
        let mut read = false;
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, .. } if local.0 as usize == l => read = true,
                Op::StoreLocal { local, src, write_mask, .. }
                    if local.0 as usize == l
                        && write_mask & full == full
                        && matches!(m.def(src.val), Some(Op::ConstF32(_)))
                        && !matches!(m.origin_of(ValueId(i as u32)), Some(Origin::Init { .. })) =>
                {
                    return Err(shape(
                        "a local stored whole with a constant other than its declaration's initializer (an \
                         assignment, or a global's initializer: not built)",
                    ));
                }
                _ => {}
            }
        }
        if !read {
            return Err(shape("a local never read (GLSL's dead code removes its assignments)"));
        }
    }
    Ok(())
}

/// A matrix column the IR reads: `LoadUniform` of column `col` of the
/// matrix uniform `u` (element `elem` of an array).
fn column_of(m: &Module<'_>, v: ValueId) -> Option<(usize, u16, u8)> {
    let Some(&Op::LoadUniform { dword_off, comps }) = m.def(v) else { return None };
    let (u, at) = uniform_at(m, dword_off)?;
    let (_, rows, cols) = float_type(m.uniforms[u].gl_type)?;
    (cols > 1 && at.lane == 0 && comps == rows).then_some((u, at.elem, at.col))
}

/// Mark each `m * v` of the front end's `MatOrder::MesaGlsl` order
/// (`fmul(m[1], v.y)`, `ffma(m[0], v.x, _)`, then `ffma(m[j], v[j], _)` for
/// j = 2 up: ir.rs `MatOrder`), its terms `Origin::MatVec` in the table,
/// whose columns are one uniform matrix's and whose terms have no other
/// reader. A term left unmarked is refused ([`Tx::alu`]).
fn mat_vec_chains(m: &Module<'_>, uses: &[u16], chain: &mut [Chain]) {
    let term = |v: ValueId| m.origin_of(v) == Some(Origin::MatVec);
    for i in (0..m.instrs.len()).rev() {
        if chain[i] != Chain::No || !matches!(m.instrs[i], Op::Alu(AluOp::Ffma, _)) || !term(ValueId(i as u32)) {
            continue;
        }
        /* the terms from the root down: (column, vector source) */
        let mut terms = [(ValueId(0), Src::id(ValueId(0))); 4];
        let mut n = 0;
        let mut at = ValueId(i as u32);
        let width = width(m, at);
        let ok = loop {
            match m.def(at) {
                Some(&Op::Alu(AluOp::Ffma, [c, v, acc])) if n < 3 && term(at) => {
                    terms[n] = (c.val, v);
                    n += 1;
                    if uses[acc.val.0 as usize] != 1 || acc.swizzle != [0, 1, 2, 3] || self::width(m, acc.val) != width
                    {
                        break false;
                    }
                    at = acc.val;
                }
                Some(&Op::Alu(AluOp::Fmul, [c, v, _])) if n >= 1 && term(at) => {
                    terms[n] = (c.val, v);
                    n += 1;
                    break true;
                }
                _ => break false,
            }
        };
        if !ok {
            continue;
        }
        /* terms[n-1] is m[1] * v.y, terms[n-2] m[0] * v.x, the rest m[j]
         * * v[j] for j = 2 up, root last */
        let lane_of = |k: usize| match n - 1 - k {
            0 => 1,
            1 => 0,
            j => j as u8,
        };
        let Some((u, elem, _)) = column_of(m, terms[0].0) else { continue };
        let fits = (0..n).all(|k| {
            let (c, v) = terms[k];
            let j = lane_of(k);
            column_of(m, c) == Some((u, elem, j))
                && v.val == terms[0].1.val
                && v.swizzle[..width as usize].iter().all(|&s| s == v.swizzle[0])
                && v.swizzle[0] == j
        });
        let (_, _, cols) = float_type(m.uniforms[u].gl_type).unwrap_or((0, 0, 0));
        let vec = terms[0].1.val;
        /* the columns and the vector are read by the product alone: Mesa
         * reads each again for each term (get_column, get_element,
         * lower_mat_op_to_vec.cpp:104-122) */
        let alone = (0..n).all(|k| uses[terms[k].0 .0 as usize] == 1) && uses[vec.0 as usize] as usize == n;
        /* a product inside a built-in's argument is not built ([`calls`]) */
        let free = (0..n).all(|k| chain[terms[k].0 .0 as usize] == Chain::No) && chain[vec.0 as usize] == Chain::No;
        if !fits || n != cols as usize || !alone || !free {
            continue;
        }
        chain[i] = Chain::Root(n as u8);
        let mut at = ValueId(i as u32);
        for k in 0..n {
            chain[terms[k].0 .0 as usize] = Chain::Inner;
            if k + 1 < n {
                let Some(&Op::Alu(_, [_, _, acc])) = m.def(at) else { break };
                chain[acc.val.0 as usize] = Chain::Inner;
                at = acc.val;
            }
        }
        /* a vector that is a variable's read is read again per term; any
         * other is first stored in a temporary (`mat_op_to_vec`,
         * :329-354) */
        if matches!(m.def(vec), Some(Op::LoadInput { .. } | Op::LoadUniform { .. } | Op::LoadLocal { index: None, .. }))
        {
            chain[vec.0 as usize] = Chain::Inner;
        }
    }
}

/// GLSL's `do_tree_grafting` (opt_tree_grafting.cpp), which runs before
/// glsl_to_nir: a local written whole once and read once (:389-395) has
/// its right-hand side moved to the read (:117-141) unless an assignment
/// between them writes a variable that right-hand side reads (:154-186).
/// Mark the store, the read and the values of the right-hand side, each of
/// which must have no other reader (a GLSL right-hand side is a tree).
///
/// GLSL grafts after it inlined the built-ins (lower_builtins.cpp, then
/// do_common_optimization): a read inside a built-in's argument counts
/// once for each copy the body makes ([`reads_of`]), and a call's
/// expansion and arguments are made inside the call, not marked.
fn grafts(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], calls: &[Call]) -> Result<(), PassError> {
    let nodes = m.nodes_of(m.body);
    let at = |id: usize| nodes.iter().position(|n| matches!(*n, Node::Instr(x) if x.0 as usize == id));
    for (l, d) in m.locals.iter().enumerate() {
        let mut store = None;
        let mut stores = 0;
        let mut read = None;
        let mut reads = 0;
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::StoreLocal { local, write_mask, .. } if local.0 as usize == l => {
                    stores += 1;
                    if write_mask & ((1 << d.ty.comps) - 1) == (1 << d.ty.comps) - 1 {
                        store = Some(i);
                    }
                }
                Op::LoadLocal { local, .. } if local.0 as usize == l => {
                    reads += reads_of(chain, calls, i);
                    read = Some(i);
                }
                _ => {}
            }
        }
        let (Some(s), Some(r), 1, 1) = (store, read, stores, reads) else { continue };
        if matches!(chain[r], Chain::Arg { .. }) {
            return Err(shape("a local read once, inside a built-in's argument (GLSL grafts it into the body)"));
        }
        let (Some(ps), Some(pr)) = (at(s), at(r)) else { continue };
        if pr < ps {
            continue;
        }
        let Op::StoreLocal { src, .. } = m.instrs[s] else { continue };
        /* the right-hand side: the stored value and what it is made of,
         * down to the reads; the locals it reads */
        let mut tree = [ValueId(0); 64];
        let mut n = 1;
        tree[0] = src.val;
        let mut k = 0;
        while k < n {
            let v = tree[k];
            k += 1;
            if let Some(&Op::Alu(a, srcs)) = m.def(v) {
                for x in &srcs[..a.arity()] {
                    if matches!(m.def(x.val), Some(Op::ConstF32(_))) || tree[..n].contains(&x.val) {
                        continue;
                    }
                    if n == tree.len() {
                        return Err(shape("a grafted right-hand side of more than 64 values"));
                    }
                    tree[n] = x.val;
                    n += 1;
                }
            }
        }
        let killed = nodes[ps + 1..pr].iter().any(|node| {
            let Node::Instr(id) = *node else { return false };
            let Some(&Op::StoreLocal { local, .. }) = m.instr(id) else { return false };
            tree[..n].iter().any(|&v| matches!(m.def(v), Some(&Op::LoadLocal { local: x, .. }) if x == local))
        });
        if killed {
            continue;
        }
        for &v in &tree[..n] {
            let i = v.0 as usize;
            if matches!(m.def(v), Some(Op::ConstF32(_))) || matches!(chain[i], Chain::Step | Chain::Arg { .. }) {
                continue;
            }
            if uses[i] != 1 || chain[i] != Chain::No {
                return Err(shape("a grafted right-hand side with a shared value or a matrix product"));
            }
            chain[i] = Chain::Graft(r as u32);
        }
        if chain[r] != Chain::No {
            return Err(shape("a grafted local read by a matrix product"));
        }
        chain[s] = Chain::GraftStore;
        chain[r] = Chain::GraftRead(s as u32);
    }
    Ok(())
}

/// How many times GLSL reads the value `i`: once, or, inside a built-in's
/// argument, once for each copy of it the body makes (builtins.rs
/// [`builtins::reads`]), of each copy of that call.
fn reads_of(chain: &[Chain], calls: &[Call], i: usize) -> u32 {
    let mut n = 1u32;
    let mut v = i;
    while let Chain::Arg { call, k } = chain[v] {
        let Some(c) = calls.iter().find(|c| c.r == call) else { break };
        n *= u32::from(builtins::reads(c.body, usize::from(k)));
        v = call as usize;
    }
    n
}

/// The constructors with a constant argument and another one: the stores
/// to a compiler temporary (a local with no name; lower.rs builds a
/// constructor as one masked store per argument and a read) before its
/// first read.
fn ctors(m: &Module<'_>, chain: &mut [Chain]) {
    for (l, d) in m.locals.iter().enumerate() {
        if !d.name.is_empty() {
            continue;
        }
        let (mut first, mut consts, mut others) = (None, 0, 0);
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, .. } if local.0 as usize == l => break,
                Op::StoreLocal { local, src, index: None, .. } if local.0 as usize == l => {
                    first.get_or_insert(i);
                    if matches!(m.def(src.val), Some(Op::ConstF32(_))) {
                        consts += 1;
                    } else {
                        others += 1;
                    }
                }
                _ => {}
            }
        }
        let Some(first) = first else { continue };
        if consts == 0 || others == 0 || chain[first] != Chain::No {
            continue;
        }
        for (i, op) in m.instrs.iter().enumerate() {
            match *op {
                Op::LoadLocal { local, .. } if local.0 as usize == l => break,
                Op::StoreLocal { local, src, index: None, .. }
                    if local.0 as usize == l && matches!(m.def(src.val), Some(Op::ConstF32(_))) =>
                {
                    chain[i] = Chain::CtorConst;
                }
                _ => {}
            }
        }
        chain[first] = Chain::CtorFirst(l as u32);
    }
}

/// GLSL IR evaluates an assignment's right-hand side, a tree, inside the
/// assignment; the front end computes a constructor's arguments first and
/// stores them after (lower.rs `constructor`), so an argument can
/// come ahead of an earlier argument's store. The right-hand side of a
/// store (its value and what that is made of, each read by it alone) that
/// starts ahead of the previous store is made at its store, in its order,
/// the grafted locals' reads in it with it ([`Chain::DeferGraft`]): GLSL
/// grafts a local's right-hand side into the argument, which is evaluated
/// at its store (`float s = a.x + a.y; float r = a.z * a.w; vec4(s, r,
/// ..)` computes `a.z * a.w` after the store of `s`). A local read in the
/// moved tree that a store in between writes is refused.
///
/// A matrix product in a right-hand side is flattened into its own
/// assignment right before the statement (`do_expression_flattening`,
/// lower_mat_op_to_vec.cpp:96, ir_expression_flattening.cpp:62-79), so
/// after the assignments the IR puts between the product and its store (a
/// constructor's): the store is its holder, and a store that holds one has
/// its whole right-hand side made at it. The flattening visitor handles an
/// expression's operands when it leaves the expression, in operand order
/// (ir_rvalue_visitor.cpp `visit_leave`), so the products of one statement
/// are flattened in the order of (their parent's place in the tree, their
/// operand), the parent being the operation that reads the product or the
/// assignment. A product's vector that is not a variable's read is made in
/// the product's own `mat_op_to_vec` assignment ([`Chain::DeferVec`]).
fn defer_rhs(m: &Module<'_>, uses: &[u16], chain: &mut [Chain], holder: &mut [(u32, u32)]) -> Result<(), PassError> {
    let nodes = m.nodes_of(m.body);
    let at = |id: u32| nodes.iter().position(|n| matches!(*n, Node::Instr(x) if x.0 == id)).unwrap_or(usize::MAX);
    let own = |chain: &[Chain], v: ValueId| {
        uses.get(v.0 as usize) == Some(&1)
            && chain[v.0 as usize] == Chain::No
            && matches!(
                m.def(v),
                Some(Op::Alu(..) | Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
            )
    };
    let root = |chain: &[Chain], v: ValueId| {
        uses.get(v.0 as usize) == Some(&1) && matches!(chain[v.0 as usize], Chain::Root(_))
    };
    let mut prev = None;
    for (p, node) in nodes.iter().enumerate() {
        let Node::Instr(id) = *node else { continue };
        let src = match m.instrs.get(id.0 as usize) {
            Some(&Op::StoreLocal { src, index: None, .. }) | Some(&Op::StoreOutput { src, .. }) => src,
            _ => continue,
        };
        if matches!(chain[id.0 as usize], Chain::GraftStore | Chain::CtorConst) {
            continue;
        }
        let mut tree = [ValueId(0); 64];
        let mut n = 0;
        let mut roots = 0;
        /* the grafted locals' reads in it ([`Chain::GraftRead`]), which
         * stand for their right-hand sides */
        let mut reads = [ValueId(0); 64];
        let mut nr = 0;
        let graft_read = |chain: &[Chain], v: ValueId| matches!(chain[v.0 as usize], Chain::GraftRead(_));
        if graft_read(chain, src.val) {
            reads[0] = src.val;
            nr = 1;
        }
        if own(chain, src.val) {
            tree[0] = src.val;
            n = 1;
        } else if root(chain, src.val) {
            holder[src.val.0 as usize] = (id.0, id.0 << 2);
            roots += 1;
        }
        let mut k = 0;
        while k < n {
            if let Some(&Op::Alu(a, srcs)) = m.def(tree[k]) {
                for (o, x) in srcs[..a.arity()].iter().enumerate() {
                    if graft_read(chain, x.val) && !reads[..nr].contains(&x.val) {
                        if nr == reads.len() {
                            return Err(shape("a right-hand side of more than 64 grafted locals"));
                        }
                        reads[nr] = x.val;
                        nr += 1;
                    }
                    if root(chain, x.val) && holder[x.val.0 as usize].0 == NO_HOLDER {
                        holder[x.val.0 as usize] = (id.0, tree[k].0 << 2 | o as u32);
                        roots += 1;
                    } else if own(chain, x.val) && !tree[..n].contains(&x.val) {
                        if n == tree.len() {
                            return Err(shape("a right-hand side of more than 64 values"));
                        }
                        tree[n] = x.val;
                        n += 1;
                    }
                }
            }
            k += 1;
        }
        let ahead = prev.is_some_and(|prev| tree[..n].iter().chain(&reads[..nr]).any(|v| at(v.0) < prev));
        if ahead || roots > 0 {
            /* a local the moved tree reads (a grafted right-hand side's
             * included) that a store between the read and this store
             * writes: GLSL reads it after that store, where the IR has
             * the older value, and does not graft a right-hand side
             * across it (`float x = t.x; vec4(x, (t = u).y, ..)`) */
            let stored_between = |v: ValueId| {
                let Some(&Op::LoadLocal { local, .. }) = m.def(v) else { return false };
                let between = nodes.get(at(v.0).saturating_add(1)..p).unwrap_or(&[]);
                between.iter().any(|node| {
                    matches!(*node, Node::Instr(x) if matches!(m.instr(x), Some(&Op::StoreLocal { local: l, .. }) if l == local))
                })
            };
            let graft_stored = reads[..nr]
                .iter()
                .any(|&r| (0..chain.len()).any(|k| chain[k] == Chain::Graft(r.0) && stored_between(ValueId(k as u32))));
            if graft_stored || tree[..n].iter().any(|&v| stored_between(v)) {
                return Err(shape(
                    "a right-hand side the IR computes ahead of a store to a local it reads (GLSL reads the \
                     local after that store and grafts nothing across it)",
                ));
            }
            for v in &tree[..n] {
                chain[v.0 as usize] = Chain::Defer(id.0);
            }
            for r in &reads[..nr] {
                let Chain::GraftRead(graft) = chain[r.0 as usize] else { continue };
                chain[r.0 as usize] = Chain::DeferGraft { graft, store: id.0 };
            }
        }
        prev = Some(p);
    }
    /* each product's vector, when it is not read again per term */
    for r in 0..chain.len() {
        if !matches!(chain[r], Chain::Root(_)) {
            continue;
        }
        if holder[r].0 == NO_HOLDER {
            return Err(shape("a matrix product outside an assignment's tree (a shared or grafted value)"));
        }
        let Some(&Op::Alu(_, [_, v, _])) = m.def(ValueId(r as u32)) else { continue };
        /* read by the product's terms alone (mat_vec_chains) */
        if chain[v.val.0 as usize] != Chain::No || !matches!(m.def(v.val), Some(Op::Alu(..))) {
            continue;
        }
        let mut tree = [ValueId(0); 64];
        tree[0] = v.val;
        let mut n = 1;
        let mut k = 0;
        while k < n {
            if let Some(&Op::Alu(a, srcs)) = m.def(tree[k]) {
                for x in &srcs[..a.arity()] {
                    if own(chain, x.val) && !tree[..n].contains(&x.val) {
                        if n == tree.len() {
                            return Err(shape("a right-hand side of more than 64 values"));
                        }
                        tree[n] = x.val;
                        n += 1;
                    }
                }
            }
            k += 1;
        }
        for v in &tree[..n] {
            chain[v.0 as usize] = Chain::DeferVec(r as u32);
        }
    }
    Ok(())
}

/// [`saturates`]'s refusal of the four rules not built.
const SAT_OF_MIN_OR_MAX: &str =
    "a min of a max with constants that GLSL's opt_algebraic makes sat(min(x, b)) or sat(max(x, b)) (not built yet)";
/// [`saturates`]'s refusal of constants no rule takes.
const NO_SAT_RULE: &str =
    "a min of a max with constants no saturate rule takes (GLSL's do_minmax_prune may drop an operand; not modelled)";

/// GLSL's opt_algebraic makes a min of a max with constants a saturate
/// (opt_algebraic.cpp:286-356, in `do_common_optimization`,
/// glsl_parser_extras.cpp:2602-2605): for `min(max(x, y), c)` or
/// `max(min(x, y), c)`, either operand order, `c` a constant (`op_const`,
/// :259-261) and `y` a literal (`as_constant`, :303-316), the first of its
/// rules that holds, `x` and `y` taken in the inner operation's operand
/// order. Ported: `min(max(x, 0.0), 1.0)` and `max(min(x, 1.0), 0.0)` are
/// `sat(x)` (:319-329; `is_zero` and `is_one` of every lane, ir.cpp
/// :1545-1621), [`Sat`]; the other four rules (`sat(min(x, b))`,
/// `sat(max(x, b))`, :331-353) and the constants no rule takes are refused,
/// and so are the shapes where the IR does not say what GLSL sees:
///
/// - an assignment to an invariant variable is skipped (:79-90), and
///   `propagate_invariance` (glsl_parser_extras.cpp:2597, :2612) makes the
///   variables an invariant one reads invariant: a stage with an invariant
///   output is outside the class ([`scope::owns`]);
/// - `do_minmax_prune` runs first (:2603) and drops an operand of a tree
///   of mins and maxes whose constant ranges say it is redundant
///   (opt_minmax.cpp:356-487). For `min(max(x, 0.0), 1.0)` alone the
///   ranges `[0, inf)` and `[1, 1]` overlap and nothing is dropped; an `x`
///   that is a min or max itself, or a min or max reading the result,
///   joins the tree and is refused;
/// - the inner operation read through a swizzle (no `ir_expression` then,
///   :261, :295-298), by another reader, or through a grafted local
///   (grafted before the rule runs, :2602).
fn saturates(m: &Module<'_>, uses: &[u16], chain: &[Chain], calls: &[Call], sat: &mut [Sat]) -> Result<(), PassError> {
    let literal = |x: Src| matches!(m.def(x.val), Some(Op::ConstF32(_)));
    for i in 0..m.instrs.len() {
        let v = ValueId(i as u32);
        let Op::Alu(a @ (AluOp::Fmin | AluOp::Fmax), s) = m.instrs[i] else { continue };
        /* a built-in's expansion, or a call whose body is built
         * (builtins.rs: clamp's saturate is its own) */
        if chain[i] == Chain::Step || calls.iter().any(|c| c.r == v.0) {
            continue;
        }
        let w = usize::from(width(m, v).clamp(1, 4));
        /* whether every lane literal `x` gives over the operation's lanes
         * holds `f`; false for no literal */
        let every = |x: Src, f: &dyn Fn(f32) -> bool| match m.def(x.val) {
            Some(&Op::ConstF32(b)) => x.swizzle[..w].iter().all(|&c| f(f32::from_bits(b[c as usize & 3]))),
            _ => false,
        };
        let cond = if a == AluOp::Fmin { AluOp::Fmax } else { AluOp::Fmin };
        for op in 0..2 {
            let (inner, c) = (s[op], s[1 - op]);
            if !literal(c) {
                continue;
            }
            /* a local GLSL grafts first (`float t = max(x, 0.0); min(t,
             * 1.0)`): its right-hand side is made at the read */
            if let Chain::GraftRead(st) = chain[inner.val.0 as usize] {
                if let Some(&Op::StoreLocal { src, .. }) = m.instr(IrInstr(st)) {
                    if matches!(m.def(src.val), Some(&Op::Alu(o, t)) if o == cond && (literal(t[0]) || literal(t[1]))) {
                        return Err(shape(
                            "a min of a max with constants through a grafted local (GLSL's opt_algebraic may make it \
                             a saturate)",
                        ));
                    }
                }
            }
            let Some(&Op::Alu(o, t)) = m.def(inner.val) else { continue };
            if o != cond || !(literal(t[0]) || literal(t[1])) {
                continue;
            }
            /* the first rule that holds (:316-353), x = t[k], y = t[1 - k]:
             * Some(x) for sat(x), None for a sat(min) or sat(max) */
            let mut rule = None;
            for k in 0..2 {
                let (x, y) = (t[k], t[1 - k]);
                if !literal(y) {
                    continue;
                }
                let (zero, one) = (|l: f32| l == 0.0, |l: f32| l == 1.0);
                let (sat_x, sat_op) = if a == AluOp::Fmin {
                    (
                        every(y, &zero) && every(c, &one),
                        (every(y, &zero) && every(c, &|l| l < 1.0)) || (every(y, &|l| l > 0.0) && every(c, &one)),
                    )
                } else {
                    (
                        every(y, &one) && every(c, &zero),
                        (every(y, &|l| l < 1.0) && every(c, &zero)) || (every(y, &one) && every(c, &|l| l > 0.0)),
                    )
                };
                if sat_x || sat_op {
                    rule = Some(sat_x.then_some(x));
                    break;
                }
            }
            let x = match rule {
                Some(Some(x)) => x,
                Some(None) => return Err(shape(SAT_OF_MIN_OR_MAX)),
                None => return Err(shape(NO_SAT_RULE)),
            };
            let j = inner.val.0 as usize;
            let identity = inner.swizzle[..w].iter().enumerate().all(|(l, &c)| usize::from(c) == l);
            if !identity || usize::from(width(m, inner.val).clamp(1, 4)) != w || uses[j] != 1 || chain[j] != chain[i] {
                return Err(shape("a min of a max with constants whose inner value is swizzled or shared"));
            }
            let read_by_minmax = m.instrs.iter().any(|op| {
                let mut r = false;
                if matches!(op, Op::Alu(AluOp::Fmin | AluOp::Fmax, _)) {
                    op.for_each_src(|y| r |= y.val == v);
                }
                r
            });
            if read_by_minmax || matches!(m.def(x.val), Some(Op::Alu(AluOp::Fmin | AluOp::Fmax, _))) {
                return Err(shape(
                    "a saturate in a longer tree of mins and maxes (GLSL's do_minmax_prune runs first; not modelled)",
                ));
            }
            sat[j] = Sat::Inner;
            sat[i] = Sat::Root(x);
            break;
        }
    }
    Ok(())
}

/// Where a uniform dword is: element, column and lane of its declaration.
#[derive(Clone, Copy, Debug)]
struct At {
    elem: u16,
    col: u8,
    lane: u8,
}

/// The uniform declaration `dword_off` is in, and where in it.
fn uniform_at(m: &Module<'_>, dword_off: u16) -> Option<(usize, At)> {
    let u = m.uniforms.iter().position(|u| {
        (u32::from(u.dword_off)..u32::from(u.dword_off) + u32::from(u.dwords.max(1))).contains(&u32::from(dword_off))
    })?;
    let d = &m.uniforms[u];
    let (_, _, cols) = float_type(d.gl_type)?;
    let elems = u16::from(d.array_len.max(1));
    let elem_dw = d.dwords / elems;
    let col_dw = elem_dw / u16::from(cols);
    if elem_dw == 0 || col_dw == 0 {
        return None;
    }
    let rel = dword_off - d.dword_off;
    let within = rel % elem_dw;
    Some((u, At { elem: rel / elem_dw, col: (within / col_dw) as u8, lane: (within % col_dw) as u8 }))
}

/// (components, rows, columns) of a float GL type.
fn float_type(gl_type: u16) -> Option<(u8, u8, u8)> {
    Some(match gl_type {
        0x1406 => (1, 1, 1),
        0x8B50 => (2, 2, 1),
        0x8B51 => (3, 3, 1),
        0x8B52 => (4, 4, 1),
        0x8B5A => (4, 2, 2),
        0x8B5B => (9, 3, 3),
        0x8B5C => (16, 4, 4),
        _ => return None,
    })
}

/// `glsl_precision` of a declaration: 1 highp, 2 mediump.
const HIGHP: u8 = 1;
const MEDIUMP: u8 = 2;

/// `gl_vert_attrib` and `gl_varying_slot` / `gl_frag_result` numbers
/// (shader_enums.h) the variables carry; nothing here prints them.
const VERT_ATTRIB_GENERIC0: i32 = 15;
const VARYING_SLOT_POS: i32 = 0;
const VARYING_SLOT_PSIZ: i32 = 12;
const FRAG_RESULT_COLOR: i32 = 2;

/// The pass name of the translation's refusals.
pub const PASS: &str = "glsl_to_nir";

fn shape(what: &'static str) -> PassError {
    PassError::Refused { pass: PASS, shape: what }
}

impl<'a> Tx<'_, '_, '_, 'a> {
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
        if broadcast && !matches!(self.m.def(s.val), Some(Op::ConstF32(_))) {
            match self.m.splat_of(s.val) {
                Some(Splat::Scalar) => {}
                Some(Splat::Ctor | Splat::Swizzle) => {
                    return Ok(AluSrc::from(self.rhs(s.val, def, &swz[..width as usize])?))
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
        if self.uses.get(v.0 as usize) != Some(&1) || matches!(self.m.def(v), Some(Op::ConstF32(_))) {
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
        let Some(&Op::ConstF32(bits)) = self.m.def(v) else { return Err(shape("a source not made before its user")) };
        let n = n.clamp(1, 4);
        let mut values = [0u64; 4];
        for (k, x) in values.iter_mut().enumerate().take(n as usize) {
            *x = u64::from(bits[k]);
        }
        let var = self.const_temp(BaseType::Float, &values[..n as usize])?;
        let deref = self.b.deref_var(var)?;
        let def = self.load_deref(deref, n)?;
        Ok(Val { def, swz: [0, 1, 2, 3] })
    }

    /// A `const_temp` of `values` (no precision, as glsl_to_nir.cpp:2843
    /// declares it); its initializer is stored at the end
    /// ([`Tx::initializers`]).
    fn const_temp(&mut self, base: BaseType, values: &[u64]) -> Result<VarId, PassError> {
        let n = values.len() as u8;
        let var = self.b.sh.var_create(Var {
            mode: mode::FUNCTION_TEMP,
            ty: Type::vec(base, n),
            precision: 0,
            location: -1,
            location_frac: 0,
            driver_location: 0,
            interpolation: 0,
            name: "const_temp",
        })?;
        let mut c = Const { var, values: [0; 4], n };
        c.values[..values.len()].copy_from_slice(values);
        self.consts.push(self.arena, c).map_err(|_| PassError::Mali(MaliError::OutOfScratch))?;
        Ok(var)
    }

    /// `nir_lower_variable_initializers` (nir_lower_variable_initializers
    /// .c:68-96): the initializers stored at the top of main in the order of
    /// the variables. The source's locals come first: ast_to_hir puts each
    /// declaration at the head of the body (ast_to_hir.cpp:6090-6096), so
    /// glsl_to_nir declares them first, the last declared first
    /// (glsl_to_nir.cpp:676-679 keeps each one's constant initializer).
    /// Then the `const_temp`s: glsl_to_nir makes one where it visits the
    /// `ir_constant` and reads it there (glsl_to_nir.cpp:2833-2847), each
    /// read of its own, so their order is the order of their reads in the
    /// body.
    fn initializers(&mut self) -> Result<(), PassError> {
        let n = self.b.sh.num_vars() as usize;
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        let slot = self.arena.alloc_filled(n, u32::MAX).map_err(oom)?;
        for (k, c) in self.consts.as_slice().iter().enumerate() {
            slot[c.var.0 as usize] = k as u32;
        }
        let mut order = AVec::<'a, u32>::new();
        let mut i = self.b.sh.block_first_instr(self.start);
        while !i.is_none() {
            if let Kind::Deref(d) = self.b.sh.instr(i).kind {
                let k = slot[d.var.0 as usize];
                if d.deref_type == DerefType::Var && k != u32::MAX {
                    order.push(self.arena, k).map_err(oom)?;
                    slot[d.var.0 as usize] = u32::MAX;
                }
            }
            i = self.b.sh.instr_next(i);
        }
        self.b.cursor = Cursor::BeforeBlock(self.start);
        for &(l, b) in self.inits {
            let var = self.local_var(l as usize)?;
            let comps = self.b.sh.var(var).ty.vec;
            let deref = self.b.deref_var(var)?;
            let value = self.b.load_const(32, &b.map(u64::from)[..comps as usize])?;
            self.store_deref(deref, value, comps, (1 << comps) - 1)?;
        }
        for &k in order.as_slice() {
            let c = self.consts[k as usize];
            let deref = self.b.deref_var(c.var)?;
            /* ES 2's int and float are both 32-bit */
            let value = self.b.load_const(32, &c.values[..c.n as usize])?;
            self.store_deref(deref, value, c.n, (1 << c.n) - 1)?;
        }
        if order.len() != self.consts.len() {
            return Err(PassError::Mali(MaliError::Defect(super::super::Defect::IrIndex)));
        }
        Ok(())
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

    fn made_since(&self, mark: InstrId) -> InstrId {
        if mark.is_none() {
            self.b.sh.block_first_instr(self.start)
        } else {
            self.b.sh.instr_next(mark)
        }
    }

    /// `nir_swizzle` (nir_builder.h:780-797) of `s` over `comps` lanes.
    fn swizzle(&mut self, s: AluSrc, comps: u8) -> Result<DefId, PassError> {
        Ok(nir_builder::swizzle(&mut self.b, s.def, &s.swizzle[..comps as usize])?)
    }

    fn instr(&mut self, v: ValueId) -> Result<(), PassError> {
        let i = v.0 as usize;
        let mark = self.mark(self.b.cursor);
        match self.chain[i] {
            Chain::Graft(_)
            | Chain::GraftStore
            | Chain::CtorConst
            | Chain::Defer(_)
            | Chain::DeferGraft { .. }
            | Chain::DeferVec(_)
            | Chain::Step
            | Chain::Arg { .. } => return Ok(()),
            Chain::CtorFirst(l) => {
                self.ctor_constants(l as usize)?;
                if matches!(self.m.def(v), Some(Op::StoreLocal { src, .. }) if matches!(self.m.def(src.val), Some(Op::ConstF32(_))))
                {
                    return Ok(());
                }
            }
            Chain::GraftRead(s) => {
                /* the right-hand side, in its order, then the read is it */
                for k in 0..i {
                    if self.chain[k] == Chain::Graft(v.0) {
                        self.chain[k] = Chain::No;
                        self.instr(ValueId(k as u32))?;
                    }
                }
                let Some(&Op::StoreLocal { local, src, .. }) = self.m.instr(IrInstr(s)) else {
                    return Err(shape("a grafted local"));
                };
                let comps = self.m.locals.get(local.0 as usize).map_or(4, |d| d.ty.comps).clamp(1, 4);
                let w = self.value(src.val, src.swizzle[..comps as usize].iter().map(|&c| c + 1).max().unwrap_or(1))?;
                let swz = src.swizzle.map(|c| w.swz[c as usize & 3]);
                self.vals[i] = Val { def: w.def, swz };
                self.first[i] = self.made_since(mark);
                return Ok(());
            }
            /* flattened before its holder's statement, read in it */
            Chain::Root(_) => return Ok(()),
            _ => {}
        }
        let m = self.m;
        let Some(&op) = m.def(v) else { return Err(PassError::Mali(MaliError::Defect(super::super::Defect::IrIndex))) };
        if matches!(op, Op::StoreLocal { .. } | Op::StoreOutput { .. }) {
            self.held_products(v)?;
            /* the right-hand side deferred to this store ([`defer_rhs`]),
             * a matrix product's root read from its flattening_tmp */
            for k in 0..i {
                if self.chain[k] == Chain::Defer(v.0) {
                    self.chain[k] = Chain::No;
                    self.instr(ValueId(k as u32))?;
                } else if let Chain::DeferGraft { graft, store } = self.chain[k] {
                    if store == v.0 {
                        self.chain[k] = Chain::GraftRead(graft);
                        self.instr(ValueId(k as u32))?;
                    }
                } else if matches!(self.chain[k], Chain::Root(_)) && self.holder[k].0 == v.0 {
                    let var = self.flat[k];
                    let comps = self.b.sh.var(var).ty.vec;
                    let at = self.mark(self.b.cursor);
                    let d = self.b.deref_var(var)?;
                    self.vals[k] = Val { def: self.load_deref(d, comps)?, swz: [0, 1, 2, 3] };
                    self.first[k] = self.made_since(at);
                }
            }
        }
        match op {
            /* at its first use */
            Op::ConstF32(_) => {}
            Op::Alu(a, s) => {
                if self.chain[i] == Chain::Inner || self.absorbed[i] || self.sat[i] == Sat::Inner {
                    return Ok(());
                }
                if let Some(&c) = self.calls.iter().find(|c| c.r == v.0) {
                    let made = self.call(c)?;
                    self.vals[i] = Val { def: made, swz: [0, 1, 2, 3] };
                    return Ok(());
                }
                let made = self.alu(v, a, s)?;
                self.vals[i] = Val { def: made, swz: [0, 1, 2, 3] };
            }
            Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. } => {
                if self.chain[i] == Chain::Inner {
                    return Ok(());
                }
                /* GLSL reads a variable at each dereference, and so does
                 * glsl_to_nir; the front end reads it once for several users
                 * inside a built-in's expansion (`length(v)` is `sqrt(dot(v,
                 * v))` of one read; refused by name before, [`origins`])
                 * and in `v * m` (one read for each column's dot product,
                 * lower.rs `vec_times_mat`) */
                if self.uses[i] > 1 {
                    return Err(shape("a variable read once for several users (v * m, or a built-in's expansion)"));
                }
                self.vals[i] = self.load(op)?;
                self.first[i] = self.made_since(mark);
            }
            Op::StoreLocal { local, index: None, src, write_mask } => {
                let var = self.local_var(local.0 as usize)?;
                let comps = self.b.sh.var(var).ty.vec;
                /* a masked store to a variable of the source is a store
                 * through a swizzled left-hand side; a compiler
                 * temporary's is a constructor's lane */
                let swizzled = !m.locals[local.0 as usize].name.is_empty();
                self.store(var, comps, src, write_mask & ((1 << comps) - 1), swizzled)?;
            }
            Op::StoreOutput { slot, src } => {
                let var = self.output_var(slot)?;
                let comps = self.b.sh.var(var).ty.vec;
                self.store(var, comps, src, (1 << comps) - 1, false)?;
            }
            _ => return Err(shape("an operation outside the step-1 class")),
        }
        Ok(())
    }

    /// The matrix products the store `v` holds, each flattened into its
    /// own assignment, in the order of their place ([`defer_rhs`]).
    fn held_products(&mut self, v: ValueId) -> Result<(), PassError> {
        let mut roots = [(0u32, 0u32); 16];
        let mut n = 0;
        for (k, &(store, place)) in self.holder.iter().enumerate().take(v.0 as usize) {
            if store == v.0 {
                if n == roots.len() {
                    return Err(shape("more than 16 matrix products in one statement"));
                }
                roots[n] = (place, k as u32);
                n += 1;
            }
        }
        roots[..n].sort_unstable();
        for &(_, r) in &roots[..n] {
            let Chain::Root(cols) = self.chain[r as usize] else { continue };
            self.flat[r as usize] = self.mat_vec(ValueId(r), cols)?;
        }
        Ok(())
    }

    /// A read of a variable: `deref_var` (and the derefs of a column or an
    /// element), then `load_deref` of the whole variable or column.
    fn load(&mut self, op: Op) -> Result<Val, PassError> {
        let m = self.m;
        match op {
            Op::LoadUniform { dword_off, comps } => {
                let (u, at) = uniform_at(m, dword_off).ok_or(shape("a uniform of a type other than float"))?;
                let d = m.uniforms[u];
                let (_, rows, cols) = float_type(d.gl_type).ok_or(shape("a uniform of a type other than float"))?;
                if d.inner > 1 || d.name.contains('.') || d.name.starts_with("gl_") {
                    return Err(shape("a struct or built-in uniform"));
                }
                if at.lane + comps > rows {
                    return Err(shape("a uniform read across columns"));
                }
                let var = self.uniform_var(u, rows, cols)?;
                /* `u[e][c]`: the column's index, the element's, the
                 * variable, then the two derefs */
                let col = if cols > 1 { Some(self.index(u32::from(at.col))?) } else { None };
                let elem = if d.array_len > 1 { Some(self.index(u32::from(at.elem))?) } else { None };
                let mut deref = self.b.deref_var(var)?;
                for k in [elem, col].into_iter().flatten() {
                    let i = self.b.sh.deref_array_create(deref, k)?;
                    self.b.insert(i)?;
                    deref = self.b.sh.instr(i).def;
                }
                let def = self.load_deref(deref, rows)?;
                let mut swz = [0u8; 4];
                for (k, l) in swz.iter_mut().enumerate() {
                    *l = (at.lane + k as u8).min(rows - 1);
                }
                Ok(Val { def, swz })
            }
            Op::LoadInput { slot, .. } => {
                let k = m.inputs.iter().position(|d| d.slot() == slot).ok_or(shape("an input with no declaration"))?;
                let d = m.inputs[k];
                let (comps, _, cols) = float_type(d.gl_type).ok_or(shape("an input of a type other than float"))?;
                if cols > 1 {
                    return Err(shape(match slot {
                        IoSlot::Attrib(_) => "a matrix attribute",
                        _ => "a matrix input varying",
                    }));
                }
                if !matches!(slot, IoSlot::Attrib(_)) && link_varyings::several_declarations(m.inputs, k) {
                    return Err(shape("an array input varying"));
                }
                if self.inputs[k].is_none() {
                    let location = match slot {
                        IoSlot::Attrib(l) => VERT_ATTRIB_GENERIC0 + i32::from(l),
                        _ => self.varying_location(k)?,
                    };
                    self.inputs[k] = self.var(mode::SHADER_IN, comps, 1, 0, HIGHP, location, d.name)?;
                }
                let deref = self.b.deref_var(self.inputs[k])?;
                let def = self.load_deref(deref, comps)?;
                Ok(Val { def, swz: [0, 1, 2, 3] })
            }
            Op::LoadLocal { local, index: None, .. } => {
                let var = self.local_var(local.0 as usize)?;
                let comps = self.b.sh.var(var).ty.vec;
                let deref = self.b.deref_var(var)?;
                let def = self.load_deref(deref, comps)?;
                Ok(Val { def, swz: [0, 1, 2, 3] })
            }
            _ => Err(shape("a read of something other than a variable")),
        }
    }

    /// The variable of output `slot`.
    fn output_var(&mut self, slot: IoSlot) -> Result<VarId, PassError> {
        let m = self.m;
        let k = m.outputs.iter().position(|d| d.slot() == slot).ok_or(shape("an output with no declaration"))?;
        let d = m.outputs[k];
        let (comps, _, cols) = float_type(d.gl_type).ok_or(shape("an output of a type other than float"))?;
        if cols > 1 {
            return Err(shape("a matrix output"));
        }
        if d.kind == IoKind::Varying && link_varyings::several_declarations(m.outputs, k) {
            return Err(shape("an array output varying"));
        }
        if self.outputs[k].is_none() {
            /* the built-ins' precisions: builtin_variables.cpp:1371
             * (gl_FragColor mediump), :1576 (gl_Position highp),
             * :1587-1591 (gl_PointSize mediump in ES 1.00) */
            let (location, precision) = match d.kind {
                IoKind::Position => (VARYING_SLOT_POS, HIGHP),
                IoKind::PointSize => (VARYING_SLOT_PSIZ, MEDIUMP),
                IoKind::Colour if d.name == "gl_FragColor" => (FRAG_RESULT_COLOR, MEDIUMP),
                IoKind::Varying => (self.varying_location(k)?, HIGHP),
                _ => return Err(shape("an output other than gl_Position, gl_PointSize, gl_FragColor or a varying")),
            };
            self.outputs[k] = self.var(mode::SHADER_OUT, comps, 1, 0, precision, location, d.name)?;
        }
        Ok(self.outputs[k])
    }

    /// The location of the stage's varying declaration `k` at this point:
    /// the link's temporary one, -1 for a varying the other stage does not
    /// use ([`Placement::location`]).
    fn varying_location(&self, k: usize) -> Result<i32, PassError> {
        match self.place {
            Some(p) => Ok(p.location(self.m.stage, k)),
            /* shader_of refused such a stage (link_varyings::alone) */
            None => Err(shape("a varying, which the link places by the program's other stage (none given)")),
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
        if one && !matches!(self.m.def(v), Some(Op::ConstF32(_))) {
            match self.m.splat_of(v) {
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

    /// `deref_var`, then the value (glsl_to_nir.cpp:1921-1947: the
    /// right-hand side, packed, then spread over the written lanes), then
    /// `store_deref`.
    fn store(&mut self, var: VarId, comps: u8, src: Src, mask: u8, swizzled: bool) -> Result<(), PassError> {
        let deref = self.lhs(var)?;
        let full = (1u8 << comps) - 1;
        let (def, swz) = self.lanes(src, comps, mask)?;
        let value = if mask == full {
            self.rhs(src.val, def, &swz[..comps as usize])?
        } else {
            /* the packed right-hand side: the IR's lanes for the written
             * lanes, in order */
            let mut packed = [0u8; 4];
            let mut n = 0;
            for c in 0..comps as usize {
                if mask >> c & 1 != 0 {
                    packed[n] = swz[c];
                    n += 1;
                }
            }
            let mut rhs = self.rhs(src.val, def, &packed[..n])?;
            let mut spread = [0u8; 4];
            let mut k = 0;
            for (c, l) in spread.iter_mut().enumerate().take(comps as usize) {
                if mask >> c & 1 != 0 {
                    *l = k;
                    k += 1;
                }
            }
            if swizzled {
                /* ir_assignment::set_lhs (ir.cpp:68-120) moves the
                 * left-hand side's swizzle onto the right-hand side: a
                 * swizzle to the variable's width, then one back to the
                 * written lanes. The IR does not keep the order of the
                 * left-hand side's lanes (`t.zx = v` is `t.xz = v.yx`);
                 * they are taken in ascending order. */
                let wide = self.swizzle(AluSrc::swz(rhs, &spread[..comps as usize]), comps)?;
                let mut written = [0u8; 4];
                let mut k = 0;
                for c in 0..comps {
                    if mask >> c & 1 != 0 {
                        written[k] = c;
                        k += 1;
                    }
                }
                rhs = self.swizzle(AluSrc::swz(wide, &written[..n]), n as u8)?;
            }
            self.swizzle(AluSrc::swz(rhs, &spread[..comps as usize]), comps)?
        };
        self.store_deref(deref, value, comps, mask)?;
        self.end_statement()
    }

    /// The deref of an assignment's left-hand side, made first
    /// (glsl_to_nir.cpp:1918-1919 visits it before the right-hand side;
    /// nir_lower_var_copies builds a copy's destination deref first too):
    /// before the instructions of this assignment, which are those since
    /// the previous one.
    fn lhs(&mut self, var: VarId) -> Result<DefId, PassError> {
        let at = self.statement_start();
        let (deref, _) = self.at(at, |t| Ok(t.b.deref_var(var)?))?;
        Ok(deref)
    }

    /// Where the current assignment starts: after the previous one, or
    /// after the initializers.
    fn statement_start(&self) -> Cursor {
        if self.last_store.is_none() {
            Cursor::BeforeBlock(self.start)
        } else {
            Cursor::AfterInstr(self.last_store)
        }
    }

    /// A constructor's constant lanes, as emit_inline_vector_constructor
    /// (ast_function.cpp:1534-1597) assigns them: one constant of all the
    /// constant lanes, in lane order, stored first, ahead of the
    /// constructor's other arguments, and so its `const_temp` is read
    /// before the constants those arguments read.
    fn ctor_constants(&mut self, l: usize) -> Result<(), PassError> {
        let m = self.m;
        let mut values = [0u64; 4];
        let mut lanes = [None; 4];
        for op in m.instrs.iter() {
            let Op::StoreLocal { local, src, write_mask, index: None } = *op else { continue };
            if local.0 as usize != l {
                continue;
            }
            let Some(&Op::ConstF32(bits)) = m.def(src.val) else { continue };
            for (c, lane) in lanes.iter_mut().enumerate() {
                if write_mask >> c & 1 != 0 {
                    *lane = Some(bits[src.swizzle[c] as usize & 3]);
                }
            }
        }
        let mut n = 0;
        let mut mask = 0u8;
        for (c, lane) in lanes.iter().enumerate() {
            if let Some(b) = lane {
                values[n] = u64::from(*b);
                n += 1;
                mask |= 1 << c;
            }
        }
        let var = self.local_var(l)?;
        let comps = self.b.sh.var(var).ty.vec;
        let k = self.const_temp(BaseType::Float, &values[..n])?;
        let at = self.statement_start();
        let ((), store) = self.at(at, |t| {
            let deref = t.b.deref_var(var)?;
            let d = t.b.deref_var(k)?;
            let rhs = t.load_deref(d, n as u8)?;
            let mut spread = [0u8; 4];
            let mut i = 0;
            for (c, x) in spread.iter_mut().enumerate().take(comps as usize) {
                if mask >> c & 1 != 0 {
                    *x = i;
                    i += 1;
                }
            }
            let value = t.swizzle(AluSrc::swz(rhs, &spread[..comps as usize]), comps)?;
            t.store_deref(deref, value, comps, mask)
        })?;
        self.last_store = store;
        Ok(())
    }

    /// The assignment just stored ends: the next one starts after it.
    fn end_statement(&mut self) -> Result<(), PassError> {
        let Cursor::AfterInstr(store) = self.b.cursor else { return Err(shape("nothing built")) };
        self.last_store = store;
        Ok(())
    }

    /// A GLSL IR temporary (`ir_var_temporary`, no precision) of `comps`
    /// floats; the printer numbers a second one of a name (`get_var_name`).
    fn temp(&mut self, name: &'a str, comps: u8, precision: u8) -> Result<VarId, PassError> {
        self.var(mode::FUNCTION_TEMP, comps, 1, 0, precision, -1, name)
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
        Ok(self.b.intrinsic(NirIntrinsic::LoadDeref, comps, 32, &[deref], &[Ix::Set(NirIndex::Access, 0)])?)
    }

    /// The index of an array or column deref, GLSL's `ir_constant`: an
    /// int `const_temp`, read (glsl_to_nir.cpp:2833-2847, as for a float
    /// constant). glsl_to_nir evaluates an `ir_dereference_array`'s index
    /// before its array (:2916-2929), so the index is read before the
    /// parent deref.
    fn index(&mut self, index: u32) -> Result<DefId, PassError> {
        let var = self.const_temp(BaseType::Int, &[u64::from(index)])?;
        let d = self.b.deref_var(var)?;
        self.load_deref(d, 1)
    }

    fn alu(&mut self, v: ValueId, a: AluOp, s: [Src; 3]) -> Result<DefId, PassError> {
        let m = self.m;
        /* the operation GLSL had (the origin table): `a - b` and `a / b`
         * read `b` itself, not the front end's `fneg` or `frcp` of it */
        let mut s = s;
        let lost = match (m.origin_of(v), a) {
            (Some(Origin::Sub), AluOp::Fadd) => {
                s[1] = through(m, s[1]);
                Some(NirOp::Fsub)
            }
            (Some(Origin::Div { literal: None }), AluOp::Fmul) => {
                s[1] = through(m, s[1]);
                Some(NirOp::Fdiv)
            }
            (Some(Origin::Div { literal: Some(k) }), AluOp::Fmul) => {
                let d = *m.origin_args.get(k as usize).ok_or(shape("a division whose literal is not kept"))?;
                s[1] = Src { val: d.val, swizzle: s[1].swizzle.map(|c| d.swizzle[c as usize & 3]) };
                Some(NirOp::Fdiv)
            }
            (Some(Origin::IncDec), _) => {
                return Err(shape(
                    "an increment or decrement (Mesa's scalar 1.0 and post-increment copy are not built yet)",
                ))
            }
            (Some(Origin::MatVec), _) => {
                return Err(shape(
                    "a matrix product the translation does not build (its matrix is no uniform's, or a column or \
                     the vector has another reader)",
                ))
            }
            _ => None,
        };
        /* `fsat` of the inner operation's operand (glsl_to_nir.cpp
         * :2165-2168) */
        let sat = match self.sat[v.0 as usize] {
            Sat::Root(x) => {
                s = [x; 3];
                true
            }
            _ => false,
        };
        let src_op = |k: usize| m.def(s[k].val).copied();
        let (op, ctrl) = match (lost, a) {
            (_, AluOp::Fmin | AluOp::Fmax) if sat => (NirOp::Fsat, fp::PRESERVE_NAN | fp::PRESERVE_INF),
            /* fast math, as fadd and fmul (glsl_to_nir.cpp:2382, :2423) */
            (Some(op), _) => (op, 0),
            (_, AluOp::Fadd) => (NirOp::Fadd, 0),
            (_, AluOp::Fmul) => (NirOp::Fmul, 0),
            (_, AluOp::Ffma) => return Err(shape("an ffma other than a matrix product (ES 1.00 has no fma())")),
            (_, AluOp::Fmin) => (NirOp::Fmin, fp::PRESERVE_NAN | fp::PRESERVE_INF),
            (_, AluOp::Fmax) => (NirOp::Fmax, fp::PRESERVE_NAN | fp::PRESERVE_INF),
            (_, AluOp::Fneg) => (NirOp::Fneg, fp::PRESERVE_INF),
            (_, AluOp::Fabs) => (NirOp::Fabs, fp::PRESERVE_INF),
            (_, AluOp::Fsign) => (NirOp::Fsign, 0),
            (_, AluOp::Frcp) => (NirOp::Frcp, 0),
            (_, AluOp::Frsq) => (NirOp::Frsq, 0),
            (_, AluOp::Fsqrt) => (NirOp::Fsqrt, 0),
            (_, AluOp::Fexp2) => (NirOp::Fexp2, 0),
            (_, AluOp::Flog2) => (NirOp::Flog2, 0),
            (_, AluOp::Fsin) => (NirOp::Fsin, 0),
            (_, AluOp::Fcos) => (NirOp::Fcos, 0),
            (_, AluOp::Ffloor) => (NirOp::Ffloor, 0),
            (_, AluOp::Fceil) => (NirOp::Fceil, 0),
            (_, AluOp::Ffract) => (NirOp::Ffract, 0),
            (_, AluOp::Ftrunc) => return Err(shape("an ftrunc (a front-end expansion; ES 1.00 has no trunc)")),
            (_, AluOp::Fdot2) => (NirOp::Fdot2, 0),
            (_, AluOp::Fdot3) => (NirOp::Fdot3, 0),
            (_, AluOp::Fdot4) => (NirOp::Fdot4, 0),
            _ => return Err(shape("an operation outside the step-1 class")),
        };
        let comps = width(m, v);
        let width = src_width(a, comps);
        let mut srcs = [AluSrc::from(DefId::NONE); 3];
        let n = if sat { 1 } else { a.arity() };
        let mark = self.mark(self.b.cursor);
        let mut first = InstrId::NONE;
        for k in 0..n {
            let is_const = matches!(src_op(k), Some(Op::ConstF32(_)));
            /* glsl_to_nir visits the operands in order, each a whole
             * subtree: a constant's read comes before the instructions of
             * the operands after it, which the IR made already */
            let later = (k + 1..n)
                .filter(|&j| self.uses.get(s[j].val.0 as usize) == Some(&1))
                .map(|j| self.first[s[j].val.0 as usize])
                .find(|f| !f.is_none());
            let made = match later {
                Some(at) if is_const => {
                    let before = self.b.sh.instr_prev(at);
                    srcs[k] = self.at(Cursor::BeforeInstr(at), |t| t.src(s[k], width))?.0;
                    self.made_since(before)
                }
                _ => {
                    if !is_const {
                        self.reread(s, k)?;
                    }
                    let before = self.mark(self.b.cursor);
                    srcs[k] = self.src(s[k], width)?;
                    if is_const {
                        self.made_since(before)
                    } else if self.uses.get(s[k].val.0 as usize) == Some(&1) {
                        self.first[s[k].val.0 as usize]
                    } else {
                        InstrId::NONE
                    }
                }
            };
            if first.is_none() {
                first = made;
            }
        }
        self.b.fp_math_ctrl = ctrl;
        let out = self.b.alu_comps(op, if op.info().output_size == 0 { comps } else { 0 }, &srcs[..n]);
        self.b.fp_math_ctrl = fp::FAST_MATH;
        let out = out?;
        self.first[v.0 as usize] = if first.is_none() { self.made_since(mark) } else { first };
        Ok(out)
    }

    /// glsl_to_nir reads a variable where it visits the operand that reads
    /// it, after the operands before it. GLSL's `reassociate_constant`
    /// (opt_algebraic.cpp:148-166, in `glsl::passes_nir`) can move a
    /// variable's read behind an operand the IR makes after it
    /// (`(u * 1.0) * v * 8.0` is `((8.0 * 1.0) * v) * u`): operand `k`, a
    /// variable's read of one reader made ahead of an earlier operand's
    /// first instruction, has its instructions moved to the builder's
    /// place.
    fn reread(&mut self, s: [Src; 3], k: usize) -> Result<(), PassError> {
        let i = s[k].val.0 as usize;
        let load = matches!(
            self.m.def(s[k].val),
            Some(Op::LoadUniform { .. } | Op::LoadInput { .. } | Op::LoadLocal { index: None, .. })
        );
        if !load || self.uses[i] != 1 || self.chain[i] != Chain::No || self.first[i].is_none() {
            return Ok(());
        }
        let last = self.b.sh.def_instr(self.vals[i].def);
        let behind = (0..k).any(|j| {
            let y = s[j].val.0 as usize;
            self.uses.get(y) == Some(&1) && !self.first[y].is_none() && self.follows(self.first[y], last)
        });
        if !behind {
            return Ok(());
        }
        let mut at = self.b.cursor;
        let mut x = self.first[i];
        loop {
            let next = self.b.sh.instr_next(x);
            self.b.sh.instr_move(at, x)?;
            at = Cursor::AfterInstr(x);
            if x == last {
                break;
            }
            x = next;
        }
        self.b.cursor = at;
        Ok(())
    }

    /// The instruction `a` comes after `b` in the block.
    fn follows(&self, a: InstrId, b: InstrId) -> bool {
        let mut x = self.b.sh.instr_next(b);
        while !x.is_none() {
            if x == a {
                return true;
            }
            x = self.b.sh.instr_next(x);
        }
        false
    }

    /// The body of the call `c` (builtins.rs), built here: its value. Where
    /// its expression starts is the value's first instruction (a
    /// statement of its own, smoothstep's, goes before the caller's).
    fn call(&mut self, c: Call) -> Result<DefId, PassError> {
        let mark = self.mark(self.b.cursor);
        let mut site = CallSite { t: self, c, mark };
        let v = builtins::build(&mut site, c.body, c.width)?;
        let mark = site.mark;
        if v.width != c.width {
            return Err(shape("a built-in's body of another width than its result"));
        }
        let def = if v.src.swizzle[..usize::from(v.width)].iter().enumerate().all(|(i, &l)| l as usize == i)
            && self.b.sh.def(v.src.def).comps == v.width
        {
            v.src.def
        } else {
            self.swizzle(v.src, v.width)?
        };
        self.first[c.r as usize] = self.made_since(mark);
        Ok(def)
    }

    /// The values of the argument expression at `v` made again, in their
    /// order (GLSL reads a copy of the argument where the body reads the
    /// parameter, opt_function_inlining.cpp:229-247): each value of it
    /// through [`Tx::instr`], a call inside it with its own body.
    fn remake(&mut self, v: ValueId) -> Result<(), PassError> {
        let m = self.m;
        let mut tree = [0u32; 64];
        let mut n = 0;
        let mut stack = [v; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let w = stack[sp];
            if matches!(m.def(w), Some(Op::ConstF32(_))) || tree[..n].contains(&w.0) {
                continue;
            }
            if n == tree.len() {
                return Err(shape("a built-in's argument of more than 64 values"));
            }
            tree[n] = w.0;
            n += 1;
            if self.calls.iter().any(|c| c.r == w.0) {
                continue;
            }
            if let Some(&Op::Alu(a, srcs)) = m.def(w) {
                for x in &srcs[..a.arity()] {
                    if sp == stack.len() {
                        return Err(shape("a built-in's argument of more than 64 values"));
                    }
                    stack[sp] = x.val;
                    sp += 1;
                }
            }
        }
        tree[..n].sort_unstable();
        for &w in &tree[..n] {
            let i = w as usize;
            let was = self.chain[i];
            self.chain[i] = Chain::No;
            self.vals[i] = Val::NONE;
            self.first[i] = InstrId::NONE;
            let r = self.instr(ValueId(w));
            self.chain[i] = was;
            r?;
        }
        Ok(())
    }

    /// `m * v` as GLSL IR has it when glsl_to_nir runs: flattened into
    /// its own assignment ahead of the statement that reads it
    /// (`do_expression_flattening`, lower_mat_op_to_vec.cpp:96; the
    /// temporary is `flattening_tmp`, ir_expression_flattening.cpp:74),
    /// its vector first stored in a temporary when it is not a variable's
    /// read (`mat_op_to_vec`, :329-354), then `do_mul_mat_vec`
    /// (:156-178): `fmul(m[0], v.x)`, then `fadd(r, fmul(m[j], v[j]))` for
    /// each next column, every column and lane read again from its
    /// variable (`get_column`, `get_element`, :104-122). The statement
    /// that reads the product reads `flattening_tmp` where it reads the
    /// product ([`Tx::value`]), after every product it holds is
    /// flattened.
    fn mat_vec(&mut self, root: ValueId, n: u8) -> Result<VarId, PassError> {
        let m = self.m;
        let width = width(m, root);
        /* the columns, by walking the chain again (mat_vec_chains checked it) */
        let mut cols = [ValueId(0); 4];
        let mut vec = Src::id(ValueId(0));
        let mut at = root;
        for k in 0..n as usize {
            let Some(&Op::Alu(_, [c, v, acc])) = m.def(at) else { return Err(shape("a matrix product")) };
            let j = match n as usize - 1 - k {
                0 => 1,
                1 => 0,
                j => j,
            };
            cols[j] = c.val;
            vec = v;
            at = acc.val;
        }
        if matches!(self.chain.get(vec.val.0 as usize), Some(Chain::Root(_))) {
            /* `(m * n) * v`, which GLSL's opt_algebraic rewrites as
             * `m * (n * v)` (opt_algebraic.cpp:240-252) as the front end
             * does: the inner product is flattened first and the outer
             * one reads its temporary, a form not built here yet */
            return Err(shape("a matrix product of a matrix product"));
        }
        let vec_op = *m.def(vec.val).ok_or(shape("a matrix product"))?;
        let reread = self.chain[vec.val.0 as usize] == Chain::Inner;
        let vec_var = if reread {
            VarId::NONE
        } else {
            /* the vector's own values, made in its mat_op_to_vec
             * assignment ([`Chain::DeferVec`]) */
            for k in 0..root.0 as usize {
                if self.chain[k] == Chain::DeferVec(root.0) {
                    self.chain[k] = Chain::No;
                    self.instr(ValueId(k as u32))?;
                }
            }
            let t = self.temp("mat_op_to_vec", self::width(m, vec.val), 0)?;
            let comps = self.b.sh.var(t).ty.vec;
            self.store(t, comps, Src::id(vec.val), (1 << comps) - 1, false)?;
            t
        };
        let result = self.temp("flattening_tmp", width, 0)?;
        let deref = self.lhs(result)?;
        let mut acc = DefId::NONE;
        for (j, &c) in cols.iter().enumerate().take(n as usize) {
            let col = self.load(*m.def(c).ok_or(shape("a matrix product"))?)?;
            let v = if reread {
                self.load(vec_op)?
            } else {
                let d = self.b.deref_var(vec_var)?;
                let comps = self.b.sh.var(vec_var).ty.vec;
                Val { def: self.load_deref(d, comps)?, swz: [0, 1, 2, 3] }
            };
            let lane = v.swz[j];
            let x = self.swizzle(AluSrc::swz(v.def, &[lane]), 1)?;
            let t =
                self.b.alu_comps(NirOp::Fmul, width, &[col.def.into(), AluSrc::swz(x, &[0; 4][..width as usize])])?;
            acc = if j == 0 { t } else { self.b.alu_comps(NirOp::Fadd, width, &[acc.into(), t.into()])? };
        }
        self.store_deref(deref, acc, width, (1 << width) - 1)?;
        self.end_statement()?;
        Ok(result)
    }

    fn uniform_var(&mut self, u: usize, rows: u8, cols: u8) -> Result<VarId, PassError> {
        if self.uniforms[u].is_none() {
            let d = self.m.uniforms[u];
            let array = if d.array_len > 1 { u32::from(d.array_len) } else { 0 };
            /* an array's row is named `a[0]` */
            let name = d.name.strip_suffix("[0]").unwrap_or(d.name);
            self.uniforms[u] = self.var(mode::UNIFORM, rows, cols, array, HIGHP, -1, name)?;
        }
        Ok(self.uniforms[u])
    }

    /// A local's function temporary. A compiler temporary (no name) is
    /// `tmp<n>`: the reference's normaliser renames every temporary.
    fn local_var(&mut self, l: usize) -> Result<VarId, PassError> {
        if self.locals.get(l).is_some_and(|v| v.is_none()) {
            let d = self.m.locals[l];
            let name = if d.name.is_empty() { "tmp" } else { d.name };
            /* the front end reads an output back through a local of its
             * name; glsl_to_nir reads the output variable itself */
            if self.m.outputs.iter().any(|o| o.name == name) {
                return Err(shape("an output read back (a local stands for it)"));
            }
            self.locals[l] = self.var(mode::FUNCTION_TEMP, d.ty.comps, 1, 0, HIGHP, -1, name)?;
        }
        self.locals.get(l).copied().ok_or(shape("a local with no declaration"))
    }

    #[allow(clippy::too_many_arguments)]
    fn var(
        &mut self,
        mode: u32,
        vec: u8,
        cols: u8,
        array: u32,
        precision: u8,
        location: i32,
        name: &'a str,
    ) -> Result<VarId, PassError> {
        let ty = Type {
            base: BaseType::Float,
            vec: if cols > 1 { vec } else { vec.max(1) },
            cols,
            unsized_array: false,
            array,
        };
        Ok(self.b.sh.var_create(Var {
            mode,
            ty,
            precision,
            location,
            location_frac: 0,
            interpolation: 0,
            driver_location: 0,
            name,
        })?)
    }
}

/// A call's body being built ([`Tx::call`]): builtins.rs reads the
/// parameters, makes the constants and operations, through it.
struct CallSite<'t, 'm, 's, 'r, 'a> {
    t: &'t mut Tx<'m, 's, 'r, 'a>,
    c: Call,
    /// The instruction before the call's expression ([`Site::expression`]).
    mark: InstrId,
}

impl Site for CallSite<'_, '_, '_, '_, '_> {
    fn param(&mut self, k: usize) -> Result<builtins::Val, PassError> {
        let t = &mut *self.t;
        let a = *t.m.origin_args_of(self.c.args).get(k).ok_or(shape("a built-in's argument"))?;
        let width = self.c.widths[k];
        if !matches!(t.m.def(a.val), Some(Op::ConstF32(_))) {
            t.remake(a.val)?;
        }
        Ok(builtins::Val { src: t.src(a, width)?, width })
    }

    fn imm(&mut self, x: f32) -> Result<builtins::Val, PassError> {
        let t = &mut *self.t;
        let var = t.const_temp(BaseType::Float, &[u64::from(x.to_bits())])?;
        let d = t.b.deref_var(var)?;
        Ok(builtins::Val { src: AluSrc::from(t.load_deref(d, 1)?), width: 1 })
    }

    fn alu(&mut self, op: NirOp, ctrl: u8, comps: u8, srcs: &[AluSrc]) -> Result<DefId, PassError> {
        let b = &mut self.t.b;
        b.fp_math_ctrl = ctrl;
        let out = b.alu_comps(op, comps, srcs);
        b.fp_math_ctrl = fp::FAST_MATH;
        Ok(out?)
    }

    fn swizzle(&mut self, v: builtins::Val, lanes: &[u8]) -> Result<builtins::Val, PassError> {
        let mut swz = [0u8; 4];
        for (x, &l) in swz.iter_mut().zip(lanes) {
            *x = v.src.swizzle[usize::from(l)];
        }
        let n = lanes.len() as u8;
        let def = self.t.swizzle(AluSrc::swz(v.src.def, &swz[..lanes.len()]), n)?;
        Ok(builtins::Val { src: AluSrc::from(def), width: n })
    }

    fn temp(
        &mut self,
        comps: u8,
        rhs: impl FnOnce(&mut Self) -> Result<builtins::Val, PassError>,
    ) -> Result<VarId, PassError> {
        /* before the caller's statement: after the previous one, as
         * Tx::lhs places a left-hand side */
        let at = self.t.statement_start();
        let was = self.t.b.cursor;
        self.t.b.cursor = at;
        let var = self.t.temp("compiler_temp", comps, 0)?;
        let deref = self.t.b.deref_var(var)?;
        let v = rhs(self)?;
        if v.width != comps {
            return Err(shape("a built-in's temporary of another width than its value"));
        }
        let t = &mut *self.t;
        let value = t.swizzle(v.src, comps)?;
        t.store_deref(deref, value, comps, (1 << comps) - 1)?;
        t.end_statement()?;
        if was != at {
            t.b.cursor = was;
        }
        Ok(var)
    }

    fn read(&mut self, var: VarId) -> Result<builtins::Val, PassError> {
        let t = &mut *self.t;
        let comps = t.b.sh.var(var).ty.vec;
        let d = t.b.deref_var(var)?;
        Ok(builtins::Val { src: AluSrc::from(t.load_deref(d, comps)?), width: comps })
    }

    fn expression(&mut self) {
        self.mark = self.t.mark(self.t.b.cursor);
    }
}
