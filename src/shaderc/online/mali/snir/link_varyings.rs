// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2011, 2012 Intel Corporation
// SPDX-FileCopyrightText: 2021, 2022 Valve Corporation
// Derived from Mesa 26.2.1 src/compiler/glsl/gl_nir_link_varyings.c (the
// matching of `assign_initial_varying_locations`,
// `varying_matches_assign_temp_locations` and the final places of
// `assign_final_varying_locations`) and gl_nir_lower_packed_varyings.c
// (`lower_packed_varying_needs_lowering`). The upstream part stays under
// its licence (LICENSES/MIT.txt); our changes are Apache-2.0. See NOTICE.
//! The places of a program's varyings at the point the translation stands
//! for ([`super::from_ir`], whose module doc has the link's order): the
//! temporary places of `assign_initial_varying_locations`
//! (gl_nir_link_varyings.c:3500-3747, paths under `src/compiler/glsl/` of
//! Mesa 26.2.1), from both stages of the program ([`Placement::of`]).
//!
//! - The vertex shader's outputs are walked in the order of its variables
//!   (the source's declaration order); each is paired with the fragment
//!   input of its name (`get_matching_input`, :3308-3336) and recorded
//!   (`varying_matches_record`, :2727-2817; a built-in, which has a
//!   location already, is skipped). An output no input reads, or an input
//!   no output writes, is not recorded.
//! - `varying_matches_assign_temp_locations` (:2997-3026) gives the n-th
//!   pair `VARYING_SLOT_VAR0 + n` in both stages, component 0, one slot
//!   each; a varying not paired keeps location -1.
//! - Only the varyings each stage still names take part: the others went
//!   before the link (`remove_dead_varyings_pre_linking`,
//!   gl_nir_linker.c:1182-1191, at :4104), with the reads GLSL IR's
//!   compile-time passes dropped ([`named`]).
//!
//! [`Placement::finals`] gives the places `assign_final_varying_locations`
//! makes after the link's first round (sorted and packed), for the passes
//! after the translation, which lower the IO to those places.
//!
//! So the n of a vertex output depends on which earlier ones the fragment
//! shader reads, and a fragment input's n on the vertex shader's order: a
//! stage that uses a varying needs the program's other stage, or is
//! refused ([`alone`]). A stage that uses none has nothing the link
//! places here.
//!
//! Not modelled, refused by name: a varying of more than one slot or of a
//! structure (a matrix, an array, an ES 3.00 struct; the front end splits
//! those into several declarations), a fragment input the vertex shader
//! does not declare and a varying the two stages declare with other types
//! (both a link error), and a varying whose use the IR does not tell
//! ([`named`]).

use crate::shaderc::online::arena::{AVec, Arena};
use crate::shaderc::online::ir::{self, IoDecl, IoKind, Module, Node, Op, Origin, ValueId};
use crate::shaderc::{SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

use super::{MaliError, PassError};

/// The pass name of the refusals.
pub const PASS: &str = "gl_nir_link_varyings";

/// `VARYING_SLOT_VAR0` (shader_enums.h).
pub const VARYING_SLOT_VAR0: i32 = 32;

fn refuse<T>(what: &'static str) -> Result<T, PassError> {
    Err(PassError::Refused { pass: PASS, shape: what })
}

/// One varying both stages use: a `struct match` of the linker.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Match {
    /// Its declaration in the vertex shader's `Module::outputs`.
    pub output: u16,
    /// Its declaration in the fragment shader's `Module::inputs`.
    pub input: u16,
    /// Its location in both stages at the translation's point:
    /// `VARYING_SLOT_VAR0` + its place in the list, component 0.
    pub temp: i32,
}

/// The paired varyings of a program, in the vertex shader's order.
#[derive(Clone, Copy, Debug)]
pub struct Placement<'a> {
    matches: &'a [Match],
}

/// Which of a stage's values might be GLSL constant expressions: made of
/// literals only, through operations and through locals all of whose
/// stores are such (a `const` variable, or a local the source happens to
/// store constants in: the IR does not tell the two apart everywhere).
fn constant_made<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [bool], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let k = arena.alloc_filled(m.instrs.len(), true).map_err(oom)?;
    let locals = arena.alloc_filled(m.locals.len(), true).map_err(oom)?;
    loop {
        let mut more = false;
        for (i, op) in m.instrs.iter().enumerate() {
            let mut c = match *op {
                Op::ConstF32(_) | Op::ConstI32(_) | Op::ConstBool(_) => true,
                Op::Alu(..) | Op::StoreLocal { .. } => true,
                Op::LoadLocal { local, index, .. } => {
                    index.is_none() && locals.get(local.0 as usize).copied().unwrap_or(false)
                }
                _ => false,
            };
            op.for_each_src(|s| c &= k.get(s.val.0 as usize).copied().unwrap_or(false));
            if let Op::StoreLocal { local, .. } = *op {
                if let Some(l) = locals.get_mut(local.0 as usize).filter(|l| !c && **l) {
                    *l = false;
                    more = true;
                }
            }
            k[i] = c;
        }
        if !more {
            return Ok(k);
        }
    }
}

/// A bound of what GLSL IR keeps of a stage's control flow at compile
/// time (`do_common_optimization`, run once, glsl_parser_extras.cpp:
/// 2286-2291). `do_if_simplification` (opt_if_simplification.cpp:71-99,
/// inner `if`s first) removes an `if` with nothing in either branch and
/// replaces one of a constant condition by the branch it takes;
/// `do_lower_jumps` removes what follows a `return`, `break` or
/// `continue` in its block (lower_jumps.cpp:257-310). The IR shows a
/// literal condition and an empty branch, but not every constant
/// expression nor every statement GLSL IR made: [`Bound::Most`] keeps
/// both branches of an `if` the IR cannot tell and counts its condition
/// as read, [`Bound::Least`] keeps neither and does not.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bound {
    Most,
    Least,
}

struct Flow<'a, 'k> {
    bound: Bound,
    /// [`constant_made`].
    konst: &'k [bool],
    /// Each instruction kept.
    kept: &'a mut [bool],
    /// The conditions read by the `if`s kept.
    conds: AVec<'a, u32>,
}

impl<'a> Flow<'a, '_> {
    /// Walks `r`; whether anything of it is kept.
    fn walk(&mut self, m: &Module<'_>, r: crate::shaderc::online::ir::Range, a: &Arena<'a>) -> Result<bool, PassError> {
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        let mut any = false;
        for n in m.nodes_of(r) {
            match *n {
                Node::Instr(id) => {
                    if let Some(k) = self.kept.get_mut(id.0 as usize) {
                        *k = true;
                    }
                    any = true;
                }
                Node::If { cond, then_, else_ } => {
                    if let Some(&Op::ConstBool(b)) = m.instrs.get(cond.val.0 as usize) {
                        let taken = b[usize::from(cond.swizzle[0] & 3)];
                        any |= self.walk(m, if taken { then_ } else { else_ }, a)?;
                        continue;
                    }
                    /* a constant expression other than a literal: GLSL
                     * keeps one branch, which the IR cannot tell */
                    let konst = self.konst.get(cond.val.0 as usize).copied().unwrap_or(false);
                    if konst && self.bound == Bound::Least {
                        continue;
                    }
                    let (t, e) = (self.walk(m, then_, a)?, self.walk(m, else_, a)?);
                    /* an if whose branches hold no statement for sure
                     * may be empty in GLSL IR */
                    let sure = !konst && (effect(m, then_) || effect(m, else_));
                    if (t || e) && (sure || self.bound == Bound::Most) {
                        self.conds.push(a, cond.val.0).map_err(oom)?;
                    }
                    any |= t || e;
                }
                Node::Loop { body } => {
                    self.walk(m, body, a)?;
                    any = true;
                }
                Node::Break | Node::Continue | Node::Return => return Ok(true),
            }
        }
        Ok(any)
    }
}

/// Whether the nodes of `r` hold an effect GLSL IR keeps as a statement:
/// a store, a `discard`, a jump or a nested block.
fn effect(m: &Module<'_>, r: crate::shaderc::online::ir::Range) -> bool {
    m.nodes_of(r).iter().any(|n| match *n {
        Node::Instr(id) => {
            matches!(m.instr(id), Some(Op::StoreOutput { .. } | Op::StoreLocal { .. } | Op::Discard))
        }
        _ => true,
    })
}

/// Each value of `m` that has an effect in what `flow` keeps: it reaches
/// a store of an output, a `discard`'s place or a kept branch's
/// condition, through operations and through locals (a local read by an
/// effective value makes each of its stores effective).
fn effective<'a>(m: &Module<'_>, flow: &Flow<'_, '_>, arena: &Arena<'a>) -> Result<&'a [bool], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let live = arena.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    let locals = arena.alloc_filled(m.locals.len(), false).map_err(oom)?;
    for &c in flow.conds.as_slice() {
        if let Some(l) = live.get_mut(c as usize) {
            *l = true;
        }
    }
    loop {
        let mut more = false;
        for (i, op) in m.instrs.iter().enumerate().rev().filter(|(i, _)| flow.kept[*i]) {
            let root = match *op {
                Op::StoreOutput { .. } | Op::Discard => true,
                Op::StoreLocal { local, .. } => locals.get(local.0 as usize).copied().unwrap_or(true),
                _ => false,
            };
            if !(root || live[i]) {
                continue;
            }
            live[i] = true;
            if let Op::LoadLocal { local, .. } = *op {
                if let Some(l) = locals.get_mut(local.0 as usize) {
                    more |= !*l;
                    *l = true;
                }
            }
            op.for_each_src(|s| {
                if let Some(l) = live.get_mut(s.val.0 as usize) {
                    /* a source is an earlier value: this sweep reaches it */
                    *l = true;
                }
            });
        }
        if !more {
            return Ok(live);
        }
    }
}

/// What GLSL IR at link time makes of a read whose value has no effect
/// (`Least`, `Most` of [`effective`]): kept or dropped by `do_dead_code`
/// (run once at compile time, glsl_parser_extras.cpp:2286-2291,
/// opt_dead_code.cpp:45-130), or not told by the IR.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Read {
    Kept,
    Dropped,
    Unsure,
}

/// [`Read`] of the read `i`, whose value has no effect in what `kept`
/// holds. GLSL IR has the read in the statements its value reaches
/// through operations: an expression with no statement (an expression
/// statement, a comma's left operand) makes no IR, so the read is
/// dropped. `do_dead_code` removes the assignments to a variable declared
/// in the function that is never read (referenced as often as assigned),
/// and with them their reads; an initializer assigns through an
/// `assignment_tmp` that is read (ast_to_hir.cpp:1081-1092, :4895), so the
/// read stays, and so does a read stored in a variable read somewhere.
/// The IR does not tell a never-read local of `main` (removed) from a
/// global (not declared in the function, kept), nor a temporary of its
/// own from a GLSL one: such a store is [`Read::Unsure`].
fn dead_read(m: &Module<'_>, i: usize, kept: &[bool], arena: &Arena<'_>) -> Result<Read, PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let reach = arena.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    reach[i] = true;
    /* a value that reaches no store: GLSL IR has no statement for a bare
     * operation, but one for a constructor of variables (its `vec_ctor`
     * temporary, ast_function.cpp) or a built-in's body, which the IR
     * does not tell */
    let mut verdict = Read::Unsure;
    for (j, op) in m.instrs.iter().enumerate().skip(i + 1).filter(|(j, _)| kept[*j]) {
        let mut from = false;
        op.for_each_src(|s| from |= reach.get(s.val.0 as usize).copied().unwrap_or(false));
        if !from {
            continue;
        }
        match *op {
            Op::StoreLocal { local, .. } => {
                /* referenced by a read inside a statement (do_dead_code
                 * counts the references of the IR before it removes
                 * anything) */
                let mut read = false;
                for (r, o) in m.instrs.iter().enumerate().filter(|(r, _)| kept[*r]) {
                    if matches!(*o, Op::LoadLocal { local: l, .. } if l == local) {
                        read |= in_statement(m, r, kept, arena)?;
                    }
                }
                let init = matches!(m.origin_of(ValueId(j as u32)), Some(Origin::Init { .. }));
                if read || init {
                    return Ok(Read::Kept);
                }
                verdict = Read::Unsure;
            }
            /* an output, a discard or a condition would be an effect */
            Op::StoreOutput { .. } | Op::Discard => return Ok(Read::Unsure),
            _ => reach[j] = true,
        }
    }
    Ok(verdict)
}

/// Whether the value `i` is in a statement of GLSL IR: it reaches a store
/// through operations (a bare expression makes no IR), or a kept branch's
/// condition.
fn in_statement(m: &Module<'_>, i: usize, kept: &[bool], arena: &Arena<'_>) -> Result<bool, PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let reach = arena.alloc_filled(m.instrs.len(), false).map_err(oom)?;
    reach[i] = true;
    for (j, op) in m.instrs.iter().enumerate().skip(i + 1).filter(|(j, _)| kept[*j]) {
        let mut from = false;
        op.for_each_src(|s| from |= reach.get(s.val.0 as usize).copied().unwrap_or(false));
        if from {
            if matches!(*op, Op::StoreLocal { .. } | Op::StoreOutput { .. }) {
                return Ok(true);
            }
            reach[j] = true;
        }
    }
    Ok(m.nodes.iter().any(|n| matches!(*n, Node::If { cond, .. } if reach[cond.val.0 as usize])))
}

/// Which of the stage's varyings (the vertex shader's outputs, the
/// fragment shader's inputs; by index, false for any other declaration)
/// Mesa's stage still names when the link starts
/// (`remove_dead_varyings_pre_linking` keeps those only). The vertex
/// shader names an output it stores: GLSL's dead code pass keeps every
/// assignment to an output (opt_dead_code.cpp:79-85). The fragment shader
/// names an input it reads for an effect, or for none where GLSL IR keeps
/// the read ([`dead_read`]). A varying named under one bound of [`Flow`]
/// and not the other, or by a read the IR does not tell, is refused.
fn named<'a>(m: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [bool], PassError> {
    let oom = |_| PassError::Mali(MaliError::OutOfScratch);
    let vertex = m.stage != SHC_STAGE_FRAGMENT;
    let decls = if vertex { m.outputs } else { m.inputs };
    let out = arena.alloc_filled(decls.len(), false).map_err(oom)?;
    let konst = constant_made(m, arena)?;
    let mut bounds = [Bound::Most, Bound::Least].map(|bound| Flow { bound, konst, kept: &mut [], conds: AVec::new() });
    for f in bounds.iter_mut() {
        f.kept = arena.alloc_filled(m.instrs.len(), false).map_err(oom)?;
        f.walk(m, m.body, arena)?;
    }
    let eff = [effective(m, &bounds[0], arena)?, effective(m, &bounds[1], arena)?];
    for (k, d) in decls.iter().enumerate().filter(|(_, d)| d.kind == IoKind::Varying) {
        let mut named = [Read::Dropped; 2];
        for (b, f) in bounds.iter().enumerate() {
            for (i, op) in m.instrs.iter().enumerate().filter(|(i, _)| f.kept[*i]) {
                let read = match *op {
                    Op::StoreOutput { slot, .. } if vertex && slot == d.slot() => Read::Kept,
                    Op::LoadInput { slot, .. } if !vertex && slot == d.slot() => match eff[b][i] {
                        true => Read::Kept,
                        false => dead_read(m, i, f.kept, arena)?,
                    },
                    _ => continue,
                };
                named[b] = match (named[b], read) {
                    (Read::Kept, _) | (_, Read::Kept) => Read::Kept,
                    (Read::Unsure, _) | (_, Read::Unsure) => Read::Unsure,
                    _ => Read::Dropped,
                };
            }
        }
        out[k] = match named {
            [Read::Kept, Read::Kept] => true,
            [Read::Dropped, Read::Dropped] => false,
            [Read::Unsure, _] | [_, Read::Unsure] => {
                return refuse(
                    "a fragment shader varying read only for values without an effect, where the IR \
                     does not tell whether GLSL's dead code pass drops the read",
                )
            }
            _ => {
                return refuse(
                    "a varying used only in an if whose condition is a constant expression or whose branches \
                     may be empty (GLSL's do_if_simplification keeps or removes it)",
                )
            }
        };
    }
    Ok(out)
}

/// The base type and component count of a varying of one slot (a float,
/// int or uint scalar or vector), or None.
pub(super) fn one_slot(gl_type: u16) -> Option<(Base, u8)> {
    Some(match gl_type {
        0x1406 => (Base::Float, 1),
        0x8B50 => (Base::Float, 2),
        0x8B51 => (Base::Float, 3),
        0x8B52 => (Base::Float, 4),
        0x1404 => (Base::Int, 1),
        0x8B53 => (Base::Int, 2),
        0x8B54 => (Base::Int, 3),
        0x8B55 => (Base::Int, 4),
        0x1405 => (Base::Uint, 1),
        0x8DC6 => (Base::Uint, 2),
        0x8DC7 => (Base::Uint, 3),
        0x8DC8 => (Base::Uint, 4),
        _ => return None,
    })
}

/// `glsl_get_base_type` of a varying of one slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Base {
    Float,
    Int,
    Uint,
}

/// Refuses a varying of `decls` that `m` names and that is not of one
/// slot: the front end gives each further slot of a matrix or an array its
/// own declaration `name[j]` and each member of a structure one named
/// `name.member` (lower.rs `declare_io`).
fn one_slot_each(decls: &[IoDecl<'_>], named: &[bool]) -> Result<(), PassError> {
    for d in decls.iter().zip(named).filter(|(_, n)| **n).map(|(d, _)| d) {
        let split = |e: &IoDecl<'_>| {
            e.name.len() > d.name.len() && e.name.starts_with(d.name) && e.name.as_bytes()[d.name.len()] == b'['
        };
        if one_slot(d.gl_type).is_none() || d.name.contains(['[', '.']) || decls.iter().any(split) {
            return refuse("a varying of several slots or of a structure (its place in the link is not modelled)");
        }
    }
    Ok(())
}

impl<'a> Placement<'a> {
    /// The pairs of the program of vertex shader `vs` and fragment shader
    /// `fs` (both the front end's modules, before the GLSL passes), as
    /// `assign_initial_varying_locations` records them and
    /// `varying_matches_assign_temp_locations` places them.
    pub fn of(vs: &Module<'_>, fs: &Module<'_>, arena: &Arena<'a>) -> Result<Placement<'a>, PassError> {
        if vs.stage != SHC_STAGE_VERTEX || fs.stage != SHC_STAGE_FRAGMENT {
            return refuse("a program of stages other than one vertex and one fragment shader");
        }
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        let (outs, ins) = (named(vs, arena)?, named(fs, arena)?);
        one_slot_each(vs.outputs, outs)?;
        one_slot_each(fs.inputs, ins)?;
        /* every fragment input the program uses has its output (else the
         * link fails, gl_nir_cross_validate_outputs_to_inputs) */
        for d in fs.inputs.iter().zip(ins).filter(|(_, n)| **n).map(|(d, _)| d) {
            match vs.outputs.iter().find(|o| o.kind == IoKind::Varying && o.name == d.name) {
                None => return refuse("a fragment shader varying the vertex shader does not declare (the link fails)"),
                Some(o) if o.gl_type != d.gl_type => {
                    return refuse("a varying the two stages declare with other types (the link fails)")
                }
                Some(_) => {}
            }
        }
        let mut matches = AVec::new();
        for (k, o) in vs.outputs.iter().enumerate().filter(|(k, _)| outs[*k]) {
            let Some(i) = fs.inputs.iter().enumerate().position(|(i, d)| ins[i] && d.name == o.name) else { continue };
            let temp = VARYING_SLOT_VAR0 + matches.len() as i32;
            matches.push(arena, Match { output: k as u16, input: i as u16, temp }).map_err(oom)?;
        }
        Ok(Placement { matches: matches.into_slice() })
    }

    /// The pairs, in the vertex shader's order.
    pub fn matches(&self) -> &'a [Match] {
        self.matches
    }

    /// The location at the translation's point of `stage`'s varying
    /// declaration `k` (an index into the vertex shader's `outputs` or the
    /// fragment shader's `inputs`): its pair's, or -1 when not paired.
    pub fn location(&self, stage: u32, k: usize) -> i32 {
        let mine = |m: &&Match| usize::from(if stage == SHC_STAGE_FRAGMENT { m.input } else { m.output }) == k;
        self.matches.iter().find(mine).map_or(-1, |m| m.temp)
    }
}

/// Where `assign_final_varying_locations` puts a pair after the link's
/// first `gl_nir_opts` round ([`Placement::finals`]): the place the
/// stages' IO lowering and everything after it see.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Final {
    /// `VARYING_SLOT_VAR0` + the slot.
    pub location: i32,
    /// The first component in the slot (`location_frac`).
    pub frac: u8,
    /// `gl_nir_lower_packed_varyings` replaces the variable by `packed:`
    /// variables of whole slots (gl_nir_lower_packed_varyings.c:850-990):
    /// the stores and loads of the varying become copies to and from them.
    pub packed: bool,
}

/// `MAX_VARYING` (shader_enums.h:322), in slots.
const MAX_VARYING: u32 = 32;

impl<'a> Placement<'a> {
    /// The final places of the pairs, in the order of [`Placement::matches`],
    /// as `assign_final_varying_locations` (gl_nir_link_varyings.c:
    /// 3769-3915) makes them, `fs` the fragment shader [`Placement::of`]
    /// took (the vertex shader declares the same types), with the
    /// options Mesa has on panfrost: varying packing on (the state
    /// tracker turns it off only without transform feedback and with at
    /// most 8 texture indirections, src/mesa/state_tracker/
    /// st_extensions.c:1609-1615), no
    /// power-of-two alignment (panfrost does not set
    /// `prefer_pot_aligned_varyings`), and
    /// `ARB_enhanced_layouts` (st_extensions.c:1279-1281), which lets a
    /// varying keep its variable in a shared slot.
    ///
    /// - The pairs, in the temporary order, are sorted by packing class
    ///   (the interpolation, `flat` for an integer, and the centroid bit,
    ///   `varying_matches_compute_packing_class`, :2653-2688), then by
    ///   packing order (vec4, vec2, scalar, vec3 by the component count
    ///   modulo 4, :2695-2709), then by that order
    ///   (`varying_matches_match_comparator`, :2494-2505).
    /// - Each takes the next components, a new class starting a new slot
    ///   (`varying_matches_assign_locations`, :2828-2992); a vec3 may
    ///   cross into the next slot.
    /// - With enhanced layouts (`varying_matches_store_locations`,
    ///   :3032-3123), a varying keeps its variable (it is made explicit)
    ///   unless a varying of its slot crosses a slot boundary or the
    ///   slot's varyings are of other base types; `gl_nir_lower_packed_
    ///   varyings` packs every other varying that is not a vec4
    ///   (`lower_packed_varying_needs_lowering`,
    ///   gl_nir_lower_packed_varyings.c:212-251).
    ///
    /// Refused: more varyings than `MAX_VARYING` slots hold (a link
    /// error), and an interpolation the front end does not record
    /// (`noperspective`, or `flat` and `centroid` together: it keeps one).
    pub fn finals(&self, fs: &Module<'_>, arena: &Arena<'a>) -> Result<&'a [Final], PassError> {
        let oom = |_| PassError::Mali(MaliError::OutOfScratch);
        let n = self.matches.len();
        /* each pair's base type and components, and its sort key (packing
         * class, packing order, the pair's index) */
        let types = arena.alloc_filled(n, (Base::Float, 4u8)).map_err(oom)?;
        let sorted = arena.alloc_filled(n, (0u8, 0u8, 0usize)).map_err(oom)?;
        for (i, m) in self.matches.iter().enumerate() {
            let d = fs.inputs.get(usize::from(m.input));
            let Some((base, comps)) = d.and_then(|d| one_slot(d.gl_type)) else {
                return refuse("a varying of several slots or of a structure (its place in the link is not modelled)");
            };
            /* INTERP_MODE_NONE 0, FLAT 2 (shader_enums.h:992-994); the
             * centroid bit << 3 */
            let class = match (base, d.map(|d| d.interp)) {
                (Base::Int | Base::Uint, _) | (_, Some(ir::INTERP_FLAT)) => 2u8,
                (_, Some(ir::INTERP_SMOOTH)) => 0,
                (_, Some(ir::INTERP_CENTROID)) => 1 << 3,
                _ => return refuse("a varying of an interpolation the front end does not record"),
            };
            types[i] = (base, comps);
            sorted[i] = (class, [0u8, 2, 1, 3][usize::from(comps % 4)], i);
        }
        sorted.sort_unstable();
        /* the generic location (in components) of each pair */
        let generic = arena.alloc_filled(n, 0u32).map_err(oom)?;
        let (mut location, mut previous) = (0u32, None);
        for &(class, _, i) in sorted.iter() {
            if previous != Some(class) {
                location = location.next_multiple_of(4);
            }
            previous = Some(class);
            let end = location + u32::from(types[i].1) - 1;
            if end >= MAX_VARYING * 4 {
                return refuse("more varyings than MAX_VARYING slots hold (the link fails)");
            }
            generic[i] = location;
            location = end + 1;
        }
        /* varying_matches_store_locations: the slots a crossing varying
         * touches, and the base type of each slot's components */
        let slots = MAX_VARYING as usize;
        let pack_loc = arena.alloc_filled(slots, false).map_err(oom)?;
        let loc_type = arena.alloc_filled(slots * 4, None::<Base>).map_err(oom)?;
        for (i, &(base, comps)) in types.iter().enumerate() {
            let (slot, offset) = ((generic[i] / 4) as usize, (generic[i] % 4) as usize);
            if offset + usize::from(comps) > 4 {
                pack_loc[slot] = true;
                pack_loc[slot + 1] = true;
            } else {
                loc_type[slot * 4 + offset] = Some(base);
            }
        }
        let out = arena.alloc_filled(n, Final { location: 0, frac: 0, packed: false }).map_err(oom)?;
        for (i, f) in out.iter_mut().enumerate() {
            let (base, comps) = types[i];
            let slot = (generic[i] / 4) as usize;
            let explicit = !pack_loc[slot] && loc_type[slot * 4..slot * 4 + 4].iter().flatten().all(|b| *b == base);
            *f = Final {
                location: VARYING_SLOT_VAR0 + slot as i32,
                frac: (generic[i] % 4) as u8,
                packed: !explicit && comps != 4,
            };
        }
        Ok(out)
    }
}

/// A stage translated without the program's other stage: its varyings'
/// places depend on that stage, so one that uses a varying is refused. One
/// that uses none has nothing the link places (the attributes, the
/// built-ins and the uniforms have their places before it).
pub fn alone(m: &Module<'_>, arena: &Arena<'_>) -> Result<(), PassError> {
    if named(m, arena)?.iter().any(|n| *n) {
        return refuse("a varying, which the link places by the program's other stage (none given)");
    }
    Ok(())
}
