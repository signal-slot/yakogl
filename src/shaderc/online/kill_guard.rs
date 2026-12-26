// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Discards that only uniforms decide (issue #31633).
//!
//! A fragment shader that can discard costs more than one that cannot on a
//! GPU that sorts fragments before it shades them (the PowerVR runs every
//! object of such a program as punch-through). A map page's line shader has
//!
//! ```text
//!   if (u_kill > 0.5) { if (a < u_kill) discard; }
//! ```
//!
//! and draws with `u_kill` 0: the discard cannot be reached in any fragment
//! of those draws, yet the program is one that discards. A condition that
//! reads only uniforms and constants has one value for a whole draw, so the
//! draw can know it before it starts:
//!
//! - every `discard` of the shader stands behind such a condition that
//!   fails: no fragment is discarded, and the draw can run the shader with
//!   its discards removed ([`without_discards`]), which is a program that
//!   does not discard ([`Fate::NoKill`]);
//! - one `discard` stands behind such conditions only, and all of them
//!   hold: every fragment is discarded, and the draw changes nothing
//!   ([`Fate::Nothing`]);
//! - anything else: the shader as it was compiled ([`Fate::Program`]).
//!
//! This is the analysis ([`KillGuards::of`]) and the draw's question
//! ([`KillGuards::decide`]), on the front end's IR, for every back end
//! that compiles from it. The result holds no pointer into the compile's
//! arenas: a back end keeps it with its program and asks it at each draw,
//! with the uniform words that draw has.
//!
//! # What a condition may be
//!
//! The draw computes the condition on the CPU, and the answer must be the
//! one the GPU would compute in every fragment. So a condition qualifies
//! only when it is made of operations with one answer everywhere:
//!
//! - a uniform's word read at a fixed offset, and a constant;
//! - a float comparison (`<`, `<=`, `==`, `!=`, and `>`, `>=` as the front
//!   end writes them) of two such words, with no arithmetic between the
//!   read and the comparison;
//! - the integer and bool operations `dead_branch` folds (`eval_int`): the
//!   integer comparisons, `&&`, `||`, `^^`, `!`, `any`, `all`, a select,
//!   wrapping add, multiply and negate, the bit operations.
//!
//! Not taken, so the shader keeps its kill: float arithmetic of any kind
//! (`u_a * u_b > 1.0`: the GPU may contract, reorder or compute it at
//! another width), a float to int or bool conversion, a division, a value
//! read from a local slot (a `bool` variable, a function's result), an
//! array element at a computed index, a varying, a texel, `gl_FragCoord`,
//! `gl_FrontFacing`.
//!
//! A float comparison is exact on the CPU only for the values every float
//! format compares alike. At a draw, a compared word that is a NaN, a
//! subnormal or -0.0 gives no answer ([`KillGuards::decide`] says
//! [`Fate::Program`]): a NaN's comparison is not defined in GLSL ES
//! (ES 1.00 section 4.5.2), a GPU may flush a subnormal to zero, and
//! nothing here has measured how one orders the two zeros. The comparison
//! is made at 32 bits, as the uniform array holds the words;
//! [`KillGuards::float_compares`] tells a back end whose GPU compares a
//! `mediump` value at 16 bits that the plan has one.
//!
//! # What "stands behind" means
//!
//! The front end keeps the source's tree ([`ir::Node`]). A discard's guards
//! are the qualifying conditions of the `if`s around it, each with the arm
//! the discard is in. It is certain to run under them only when nothing
//! else is around it (no other `if`, no loop) and no `return`, `break` or
//! `continue` comes before it in the shader.
//!
//! Bounds: [`MAX_GUARDS`] conditions, [`MAX_DISCARDS`] discards and
//! [`MAX_CODE`] steps for all the conditions together. A shader past one of
//! them has no plan and keeps its kill.

use super::arena::{Arena, ArenaError};
use super::dead_branch::eval_int;
use super::ir::{AluOp, Module, Node, Op, Range, Src, ValueId, ValueKind};

/// The conditions one plan holds.
pub const MAX_GUARDS: usize = 8;
/// The discards one plan holds.
pub const MAX_DISCARDS: usize = 8;
/// The steps of all the conditions of one plan.
pub const MAX_CODE: usize = 64;

/// One step of a condition: a stack machine over single 32-bit lanes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    /// Push dword `0` of the stage's flat uniform array.
    Uniform(u16),
    /// Push these bits.
    Const(u32),
    /// Pop the operation's operands (the last pushed is the last operand),
    /// push its result. A float comparison or an operation `eval_int`
    /// folds.
    Alu(AluOp),
}

/// Where one discard stands: the conditions that must hold for it to be
/// reached (it is in their `then` arm) and those that must fail (their
/// `else` arm), as bit sets of the plan's conditions.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Site {
    holds: u8,
    fails: u8,
    /// Nothing but those conditions decides whether it runs.
    certain: bool,
}

/// What a draw does about a shader's discards, for the uniform values it
/// has ([`KillGuards::decide`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fate {
    /// The shader as it was compiled: a discard may be reached in some
    /// fragments, or a condition has no exact answer for these values.
    Program,
    /// No discard can be reached: the shader without its discards
    /// ([`without_discards`]) draws the same picture.
    NoKill,
    /// Every fragment is discarded: the draw changes no pixel, depth or
    /// stencil value and counts no sample.
    Nothing,
}

/// A fragment shader's discards and the uniform-only conditions around
/// them ([`KillGuards::of`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KillGuards {
    code: [Step; MAX_CODE],
    /// Where each condition's steps end in `code` (they start where the
    /// one before ends).
    end: [u8; MAX_GUARDS],
    guards: u8,
    sites: [Site; MAX_DISCARDS],
    discards: u8,
    /// A condition compares floats (the module's note on widths).
    pub float_compares: bool,
}

/// Why a value is not a condition the draw can compute.
struct Refused;

struct Build<'s, 'a> {
    m: &'s Module<'a>,
    kinds: &'s [ValueKind],
    plan: KillGuards,
    len: usize,
    /// The value and lane each condition is, for an `if` that tests the
    /// same one again.
    seen: [(ValueId, u8); MAX_GUARDS],
    /// A `return`, `break` or `continue` came before this point.
    jumped: bool,
    /// A bound was passed: no plan.
    full: bool,
}

fn is_float_compare(op: AluOp) -> bool {
    matches!(op, AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne)
}

impl Build<'_, '_> {
    fn push(&mut self, s: Step) -> Result<(), Refused> {
        if self.len == MAX_CODE {
            self.full = true;
            return Err(Refused);
        }
        self.plan.code[self.len] = s;
        self.len += 1;
        Ok(())
    }

    /// Steps that push lane `lane` of value `v`.
    fn lane(&mut self, v: ValueId, lane: u8) -> Result<(), Refused> {
        let k = usize::from(lane & 3);
        let Some(op) = self.m.instrs.get(v.0 as usize) else { return Err(Refused) };
        match *op {
            Op::ConstF32(c) => self.push(Step::Const(c[k])),
            Op::ConstI32(c) => self.push(Step::Const(c[k] as u32)),
            Op::ConstBool(c) => self.push(Step::Const(if c[k] { u32::MAX } else { 0 })),
            Op::LoadUniform { dword_off, comps } if k < usize::from(comps.clamp(1, 4)) => {
                match dword_off.checked_add(k as u16) {
                    Some(d) => self.push(Step::Uniform(d)),
                    None => Err(Refused),
                }
            }
            Op::Alu(o, s) if is_float_compare(o) => {
                /* the words as the array and the shader's text hold them:
                 * no arithmetic between the read and the comparison */
                for src in &s[..2] {
                    let raw =
                        matches!(self.m.instrs.get(src.val.0 as usize), Some(Op::ConstF32(_) | Op::LoadUniform { .. }));
                    if !raw || self.kinds.get(src.val.0 as usize) != Some(&ValueKind::Float) {
                        return Err(Refused);
                    }
                    self.lane(src.val, src.swizzle[k])?;
                }
                self.plan.float_compares = true;
                self.push(Step::Alu(o))
            }
            /* all four lanes of the source by contract (eval.rs), folded
             * to one: three `|` or `&` of bools */
            Op::Alu(o @ (AluOp::Bany | AluOp::Ball), s) => {
                let join = if o == AluOp::Bany { AluOp::Ior } else { AluOp::Iand };
                for (i, &l) in s[0].swizzle.iter().enumerate() {
                    self.lane(s[0].val, l)?;
                    if i != 0 {
                        self.push(Step::Alu(join))?;
                    }
                }
                /* a bool: all ones or zero */
                self.push(Step::Const(0))?;
                self.push(Step::Alu(AluOp::Ine))
            }
            Op::Alu(o, s) if eval_int(o, [0; 4], [1; 4], [1; 4]).is_some() => {
                for src in &s[..o.arity()] {
                    /* integer and bool lanes only: a float's bits through
                     * an integer operation are not a condition anyone
                     * writes, and are left alone */
                    if !matches!(self.kinds.get(src.val.0 as usize), Some(ValueKind::Int | ValueKind::Bool)) {
                        return Err(Refused);
                    }
                    self.lane(src.val, src.swizzle[k])?;
                }
                self.push(Step::Alu(o))
            }
            _ => Err(Refused),
        }
    }

    /// The condition `cond` is, when the draw can compute it: its number.
    fn guard(&mut self, cond: Src) -> Option<u8> {
        let key = (cond.val, cond.swizzle[0] & 3);
        let n = usize::from(self.plan.guards);
        if let Some(g) = self.seen[..n].iter().position(|&s| s == key) {
            return Some(g as u8);
        }
        if self.kinds.get(cond.val.0 as usize) != Some(&ValueKind::Bool) {
            return None;
        }
        if n == MAX_GUARDS {
            self.full = true;
            return None;
        }
        let (len, floats) = (self.len, self.plan.float_compares);
        if self.lane(key.0, key.1).is_err() {
            /* not a condition the draw can compute: its steps so far go */
            self.len = len;
            self.plan.float_compares = floats;
            return None;
        }
        self.plan.end[n] = self.len as u8;
        self.seen[n] = key;
        self.plan.guards += 1;
        Some(n as u8)
    }

    fn walk(&mut self, r: Range, at: Site) {
        let nodes = self.m.nodes.get(r.first as usize..(r.first + r.len) as usize).unwrap_or(&[]);
        for n in nodes {
            match *n {
                Node::Instr(id) => {
                    if matches!(self.m.instrs.get(id.0 as usize), Some(Op::Discard)) {
                        let d = usize::from(self.plan.discards);
                        if d == MAX_DISCARDS {
                            self.full = true;
                            return;
                        }
                        self.plan.sites[d] = Site { certain: at.certain && !self.jumped, ..at };
                        self.plan.discards += 1;
                    }
                }
                Node::If { cond, then_, else_ } => match self.guard(cond) {
                    Some(g) => {
                        self.walk(then_, Site { holds: at.holds | 1 << g, ..at });
                        self.walk(else_, Site { fails: at.fails | 1 << g, ..at });
                    }
                    None => {
                        let inner = Site { certain: false, ..at };
                        self.walk(then_, inner);
                        self.walk(else_, inner);
                    }
                },
                Node::Loop { body, .. } => self.walk(body, Site { certain: false, ..at }),
                Node::Break | Node::Continue | Node::Return => self.jumped = true,
            }
        }
    }
}

impl KillGuards {
    /// The plan of fragment module `m`: `None` when no draw could take
    /// another fate than [`Fate::Program`] (the shader has no discard, one
    /// of its discards stands behind no qualifying condition and none is
    /// certain, or a bound is passed). `a` lends working room, given back.
    pub fn of(a: &Arena<'_>, m: &Module<'_>) -> Result<Option<KillGuards>, ArenaError> {
        if !m.instrs.iter().any(|op| matches!(op, Op::Discard)) {
            return Ok(None);
        }
        let mark = a.used();
        let n = m.instrs.len();
        let kinds = a.alloc_filled(n, ValueKind::Void)?;
        for i in 0..n {
            let k = m.value_kind(ValueId(i as u32), &kinds[..i]);
            kinds[i] = k;
        }
        let mut b = Build {
            m,
            kinds,
            plan: KillGuards {
                code: [Step::Const(0); MAX_CODE],
                end: [0; MAX_GUARDS],
                guards: 0,
                sites: [Site { holds: 0, fails: 0, certain: false }; MAX_DISCARDS],
                discards: 0,
                float_compares: false,
            },
            len: 0,
            seen: [(ValueId(0), 0); MAX_GUARDS],
            jumped: false,
            full: false,
        };
        b.walk(m.body, Site { holds: 0, fails: 0, certain: true });
        let (plan, full) = (b.plan, b.full);
        // SAFETY: `kinds` is the only thing allocated since `mark`, and
        // nothing reads it past this point: the plan was copied out.
        unsafe { a.reset_to(mark) };
        let sites = &plan.sites[..usize::from(plan.discards)];
        let every_guarded = sites.iter().all(|s| s.holds | s.fails != 0);
        let one_certain = sites.iter().any(|s| s.certain);
        Ok((!full && plan.discards != 0 && (every_guarded || one_certain)).then_some(plan))
    }

    /// The dwords of the stage's flat uniform array the conditions read
    /// (one may come more than once).
    pub fn words(&self) -> impl Iterator<Item = u16> + '_ {
        let n = usize::from(self.guards).checked_sub(1).map_or(0, |g| usize::from(self.end[g]));
        self.code[..n].iter().filter_map(|s| match *s {
            Step::Uniform(d) => Some(d),
            _ => None,
        })
    }

    /// Condition `g` for the words `word` gives; `None` when a word cannot
    /// be read or the condition has no exact answer for these values.
    fn eval(&self, g: usize, word: &impl Fn(u16) -> Option<u32>) -> Option<bool> {
        let first = if g == 0 { 0 } else { usize::from(self.end[g - 1]) };
        let mut stack = [0u32; MAX_CODE];
        let mut top = 0usize;
        for s in self.code.get(first..usize::from(self.end[g]))? {
            match *s {
                Step::Uniform(d) => {
                    stack[top] = word(d)?;
                    top += 1;
                }
                Step::Const(c) => {
                    stack[top] = c;
                    top += 1;
                }
                Step::Alu(o) => {
                    let n = o.arity();
                    if top < n {
                        return None;
                    }
                    let arg = |i: usize| if i < n { stack[top - n + i] } else { 0 };
                    let (x, y, z) = (arg(0), arg(1), arg(2));
                    let v = if is_float_compare(o) {
                        float_compare(o, x, y)?
                    } else {
                        /* `None`: an operation undefined on these operands
                         * (a shift by 32 or more) */
                        eval_int(o, [x; 4], [y; 4], [z; 4])?[0]
                    };
                    top -= n;
                    stack[top] = v;
                    top += 1;
                }
            }
        }
        (top == 1).then(|| stack[0] != 0)
    }

    /// What a draw whose uniform array holds `word(dword)` does about the
    /// discards. A word that cannot be read (`None`) and a comparison with
    /// no exact answer leave their condition unknown, and an unknown
    /// condition never moves the draw away from [`Fate::Program`].
    pub fn decide(&self, word: impl Fn(u16) -> Option<u32>) -> Fate {
        let (mut holds, mut fails) = (0u8, 0u8);
        for g in 0..usize::from(self.guards).min(MAX_GUARDS) {
            match self.eval(g, &word) {
                Some(true) => holds |= 1 << g,
                Some(false) => fails |= 1 << g,
                None => {}
            }
        }
        let sites = &self.sites[..usize::from(self.discards).min(MAX_DISCARDS)];
        if sites.iter().any(|s| s.certain && s.holds & !holds == 0 && s.fails & !fails == 0) {
            return Fate::Nothing;
        }
        /* unreachable: a condition it needs fails, or one it needs to
         * fail holds */
        if sites.iter().all(|s| s.holds & fails != 0 || s.fails & holds != 0) {
            return Fate::NoKill;
        }
        Fate::Program
    }
}

/// A float comparison of two 32-bit words, all ones or zero; `None` for a
/// word whose comparison is not the same everywhere (the module's note).
fn float_compare(op: AluOp, x: u32, y: u32) -> Option<u32> {
    let exact = |w: u32| {
        let f = f32::from_bits(w);
        !f.is_nan() && !f.is_subnormal() && w != 0x8000_0000
    };
    if !exact(x) || !exact(y) {
        return None;
    }
    let (a, b) = (f32::from_bits(x), f32::from_bits(y));
    let t = match op {
        AluOp::Flt => a < b,
        AluOp::Fle => a <= b,
        AluOp::Feq => a == b,
        AluOp::Fne => a != b,
        _ => return None,
    };
    Some(if t { u32::MAX } else { 0 })
}

/// `m` with every `discard` removed: the shader a draw runs when
/// [`KillGuards::decide`] says [`Fate::NoKill`]. The discard's instruction
/// becomes a constant nothing reads, in its own place, so no id moves;
/// `dead_branch` then removes it, the `if`s that held nothing else and what
/// only their conditions read. `m` itself when it has no discard.
pub fn without_discards<'a>(a: &Arena<'a>, m: &Module<'a>) -> Result<Module<'a>, ArenaError> {
    if !m.instrs.iter().any(|op| matches!(op, Op::Discard)) {
        return Ok(Module { ..*m });
    }
    let instrs = a.alloc_copy(m.instrs)?;
    for op in instrs.iter_mut() {
        if matches!(op, Op::Discard) {
            *op = Op::ConstI32([0; 4]);
        }
    }
    Ok(Module { instrs, uses_discard: false, ..*m })
}

#[cfg(test)]
mod tests {
    use super::super::dead_branch::fold_module;
    use super::super::eval::{self, Inputs};
    use super::super::ir::IoSlot;
    use super::super::lower::compile_to_ir;
    use super::super::sema::Stage;
    use super::*;

    const HEAD: &str = "precision mediump float;\nuniform float u_kill;\nuniform float u_b;\nuniform int u_mode;\n\
                        uniform bool u_on;\nuniform vec2 u_v;\nvarying vec4 v_col;\n";

    /// The plan of the fragment shader `HEAD` + `main`, as the back end
    /// asks for it (the module folded first), and the dword of each
    /// uniform by name.
    fn plan(main: &str) -> (Option<KillGuards>, std::vec::Vec<(std::string::String, u16)>) {
        let src = std::format!("{HEAD}void main() {{\n{main}\n}}\n");
        let mut buf = std::vec![0u8; 4 << 20];
        let a = Arena::new(&mut buf);
        let l = compile_to_ir(&a, Stage::Fragment, &src).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.msg));
        let m = fold_module(&a, &l.module).expect("scratch");
        let rows = m.uniforms.iter().map(|u| (u.name.into(), u.dword_off)).collect();
        (KillGuards::of(&a, &m).expect("scratch"), rows)
    }

    fn dword(rows: &[(std::string::String, u16)], name: &str) -> u16 {
        rows.iter().find(|r| r.0 == name).unwrap_or_else(|| panic!("uniform {name}")).1
    }

    /// `decide` with the named uniforms' first words set, every other word 0.
    fn fate(main: &str, set: &[(&str, u32)]) -> Fate {
        let (p, rows) = plan(main);
        let p = p.unwrap_or_else(|| panic!("no plan for: {main}"));
        let words: std::vec::Vec<(u16, u32)> = set.iter().map(|&(n, v)| (dword(&rows, n), v)).collect();
        p.decide(|d| Some(words.iter().find(|w| w.0 == d).map_or(0, |w| w.1)))
    }

    const F: fn(f32) -> u32 = f32::to_bits;

    #[test]
    fn a_uniform_only_condition_is_taken_and_decides_the_draw() {
        let main = "if (u_kill > 0.5) discard;\ngl_FragColor = v_col;";
        let (p, rows) = plan(main);
        let p = p.expect("a plan");
        assert!(p.float_compares);
        assert_eq!(p.words().collect::<std::vec::Vec<_>>(), [dword(&rows, "u_kill")]);
        assert_eq!(fate(main, &[("u_kill", F(0.0))]), Fate::NoKill);
        assert_eq!(fate(main, &[("u_kill", F(0.5))]), Fate::NoKill);
        assert_eq!(fate(main, &[("u_kill", F(0.75))]), Fate::Nothing);
        assert_eq!(fate(main, &[("u_kill", F(f32::INFINITY))]), Fate::Nothing);
    }

    #[test]
    fn a_per_fragment_condition_is_refused() {
        for main in [
            /* a varying */
            "if (v_col.a < 0.5) discard;\ngl_FragColor = v_col;",
            /* a varying against a uniform */
            "if (v_col.a < u_kill) discard;\ngl_FragColor = v_col;",
            /* the fragment's position */
            "if (gl_FragCoord.x < u_kill) discard;\ngl_FragColor = v_col;",
            /* the face */
            "if (gl_FrontFacing) discard;\ngl_FragColor = v_col;",
            /* one discard qualifies, the other does not */
            "if (u_kill > 0.5) discard;\nif (v_col.a < 0.5) discard;\ngl_FragColor = v_col;",
        ] {
            let (p, _) = plan(main);
            /* the last one: its first discard is certain, so it has a
             * plan, which can only ever say "nothing" or "the program" */
            if let Some(p) = p {
                assert_eq!(p.sites[..usize::from(p.discards)].iter().filter(|s| s.certain).count(), 1, "{main}");
                assert_eq!(p.decide(|_| Some(0)), Fate::Program, "{main}");
            }
        }
        let (p, _) = plan("if (v_col.a < 0.5) discard;\ngl_FragColor = v_col;");
        assert_eq!(p, None);
    }

    #[test]
    fn a_shader_without_a_discard_has_no_plan() {
        assert_eq!(plan("gl_FragColor = v_col;").0, None);
        /* a discard the fold removes is none either */
        assert_eq!(plan("if (false) discard;\ngl_FragColor = v_col;").0, None);
    }

    #[test]
    fn the_map_page_s_guard_keeps_the_kill_only_when_it_can_be_reached() {
        /* gl_test 265's statement: a uniform test around a per-fragment one */
        let main = "float a = v_col.a;\nif (u_kill > 0.5) { if (a < u_kill) discard; }\ngl_FragColor = v_col;";
        assert_eq!(fate(main, &[("u_kill", F(0.0))]), Fate::NoKill);
        assert_eq!(fate(main, &[("u_kill", F(0.75))]), Fate::Program);
    }

    #[test]
    fn float_arithmetic_and_conversions_are_refused() {
        for main in [
            "if (u_kill * u_b > 0.5) discard;",
            "if (u_kill + 0.25 > 0.5) discard;",
            "if (abs(u_kill) > 0.5) discard;",
            "if (float(u_mode) > 0.5) discard;",
            "if (int(u_kill) == 1) discard;",
            "if (u_mode / 2 == 1) discard;",
            "if (length(u_v) > 0.5) discard;",
        ] {
            let src = std::format!("{main}\ngl_FragColor = v_col;");
            assert_eq!(plan(&src).0, None, "{main}");
        }
    }

    #[test]
    fn a_condition_kept_in_a_variable_is_refused() {
        let (p, _) =
            plan("bool k = u_kill > 0.5;\nif (v_col.a > 2.0) k = false;\nif (k) discard;\ngl_FragColor = v_col;");
        assert_eq!(p, None);
    }

    #[test]
    fn integer_and_bool_conditions_are_exact() {
        let m = "if (u_mode == 2) discard;\ngl_FragColor = v_col;";
        assert_eq!(fate(m, &[("u_mode", 2)]), Fate::Nothing);
        assert_eq!(fate(m, &[("u_mode", 3)]), Fate::NoKill);
        let m = "if (u_on) discard;\ngl_FragColor = v_col;";
        assert_eq!(fate(m, &[("u_on", 1)]), Fate::Nothing);
        assert_eq!(fate(m, &[("u_on", 0)]), Fate::NoKill);
        let m = "if (!u_on && (u_mode > 1 || u_kill >= 0.5)) discard;\ngl_FragColor = v_col;";
        assert_eq!(fate(m, &[("u_on", 0), ("u_mode", 2)]), Fate::Nothing);
        assert_eq!(fate(m, &[("u_on", 0), ("u_mode", 0), ("u_kill", F(0.5))]), Fate::Nothing);
        assert_eq!(fate(m, &[("u_on", 0), ("u_mode", 0), ("u_kill", F(0.25))]), Fate::NoKill);
        assert_eq!(fate(m, &[("u_on", 1), ("u_mode", 2)]), Fate::NoKill);
    }

    #[test]
    fn vector_comparisons_read_every_lane() {
        let m = "if (u_v == vec2(1.0, 2.0)) discard;\ngl_FragColor = v_col;";
        let (p, rows) = plan(m);
        let (p, d) = (p.expect("a plan"), dword(&rows, "u_v"));
        let at = |x: f32, y: f32| {
            p.decide(|w| {
                Some(if w == d {
                    F(x)
                } else if w == d + 1 {
                    F(y)
                } else {
                    0
                })
            })
        };
        assert_eq!(at(1.0, 2.0), Fate::Nothing);
        assert_eq!(at(1.0, 0.0), Fate::NoKill);
        assert_eq!(at(0.0, 2.0), Fate::NoKill);
    }

    #[test]
    fn the_else_arm_and_nested_conditions() {
        let m = "if (u_kill > 0.5) { gl_FragColor = v_col; } else { discard; }";
        assert_eq!(fate(m, &[("u_kill", F(1.0))]), Fate::NoKill);
        assert_eq!(fate(m, &[("u_kill", F(0.0))]), Fate::Nothing);
        let m = "gl_FragColor = v_col;\nif (u_kill > 0.5) { if (u_mode == 1) discard; }";
        assert_eq!(fate(m, &[("u_kill", F(1.0)), ("u_mode", 1)]), Fate::Nothing);
        assert_eq!(fate(m, &[("u_kill", F(1.0)), ("u_mode", 0)]), Fate::NoKill);
        assert_eq!(fate(m, &[("u_kill", F(0.0)), ("u_mode", 1)]), Fate::NoKill);
    }

    #[test]
    fn a_value_with_no_exact_comparison_keeps_the_program() {
        let m = "if (u_kill > 0.0) discard;\ngl_FragColor = v_col;";
        for bits in [F(f32::NAN), 1, 0x8000_0001, 0x8000_0000] {
            assert_eq!(fate(m, &[("u_kill", bits)]), Fate::Program, "{bits:#x}");
        }
        assert_eq!(fate(m, &[("u_kill", F(0.0))]), Fate::NoKill);
        assert_eq!(fate(m, &[("u_kill", F(f32::MIN_POSITIVE))]), Fate::Nothing);
        /* a word the draw cannot read */
        let (p, _) = plan(m);
        assert_eq!(p.expect("a plan").decide(|_| None), Fate::Program);
    }

    #[test]
    fn a_discard_in_a_loop_or_after_a_return_is_never_certain() {
        let m = "for (int i = 0; i < 2; i++) { if (u_kill > 0.5) discard; }\ngl_FragColor = v_col;";
        assert_eq!(fate(m, &[("u_kill", F(1.0))]), Fate::Program);
        assert_eq!(fate(m, &[("u_kill", F(0.0))]), Fate::NoKill);
        let m = "gl_FragColor = v_col;\nif (v_col.a > 0.5) return;\nif (u_kill > 0.5) discard;";
        assert_eq!(fate(m, &[("u_kill", F(1.0))]), Fate::Program);
        assert_eq!(fate(m, &[("u_kill", F(0.0))]), Fate::NoKill);
    }

    #[test]
    fn an_unconditional_discard_is_nothing_for_every_draw() {
        assert_eq!(fate("gl_FragColor = v_col;\ndiscard;", &[]), Fate::Nothing);
    }

    #[test]
    fn too_many_conditions_or_discards_leave_the_program() {
        let mut main = std::string::String::new();
        for k in 0..=MAX_DISCARDS {
            main += &std::format!("if (u_mode == {k}) discard;\n");
        }
        main += "gl_FragColor = v_col;";
        assert_eq!(plan(&main).0, None);
    }

    /// The colour the module writes for these uniforms and this varying,
    /// or `None` when the fragment is discarded.
    fn shade(m: &Module<'_>, uniforms: &[u32], col: [f32; 4]) -> Option<[u32; 4]> {
        let io = [(IoSlot::Varying(0), col.map(f32::to_bits))];
        let o = eval::run(m, &Inputs { io: &io, uniforms }).expect("runs");
        (!o.discarded).then(|| o.output(IoSlot::FragColor(0)).expect("stored"))
    }

    /// What the plan promises, against the reference evaluator: where it
    /// says "no kill" the module without discards computes what the module
    /// computes and no fragment is discarded; where it says "nothing" every
    /// fragment is discarded.
    #[test]
    fn the_fate_is_what_the_shader_does_in_every_fragment() {
        let main = "float a = v_col.a;\nvec4 c = v_col;\nif (u_mode == 1) c.rgb *= 0.5;\n\
                    if (u_on) { discard; }\nif (u_kill > 0.5) { if (a < u_kill) discard; }\n\
                    gl_FragColor = vec4(c.rgb * a, a);";
        let src = std::format!("{HEAD}void main() {{\n{main}\n}}\n");
        let mut buf = std::vec![0u8; 4 << 20];
        let a = Arena::new(&mut buf);
        let l = compile_to_ir(&a, Stage::Fragment, &src).unwrap_or_else(|e| panic!("line {}: {}", e.line, e.msg));
        let m = fold_module(&a, &l.module).expect("scratch");
        let p = KillGuards::of(&a, &m).expect("scratch").expect("a plan");
        let bare = without_discards(&a, &l.module).expect("scratch");
        let bare = fold_module(&a, &bare).expect("scratch");
        assert!(!bare.uses_discard && !bare.instrs.iter().any(|op| matches!(op, Op::Discard)));
        let d = |n: &str| usize::from(m.uniforms.iter().find(|u| u.name == n).expect("uniform").dword_off);
        let mut seen = [0u32; 3];
        for kill in [0.0f32, 0.5, 0.6, 2.0] {
            for mode in [0u32, 1] {
                for on in [0u32, 1] {
                    let mut u = std::vec![0u32; usize::from(m.uniform_dwords)];
                    u[d("u_kill")] = kill.to_bits();
                    u[d("u_mode")] = mode;
                    u[d("u_on")] = on;
                    let fate = p.decide(|w| u.get(usize::from(w)).copied());
                    for alpha in [0.0f32, 0.55, 0.7, 1.0] {
                        let col = [0.25, 0.5, 0.75, alpha];
                        let want = shade(&l.module, &u, col);
                        match fate {
                            Fate::NoKill => {
                                assert!(want.is_some(), "kill {kill} mode {mode} on {on} alpha {alpha}");
                                assert_eq!(shade(&bare, &u, col), want);
                            }
                            Fate::Nothing => assert_eq!(want, None, "kill {kill} mode {mode} on {on} alpha {alpha}"),
                            Fate::Program => {}
                        }
                    }
                    seen[fate as usize] += 1;
                }
            }
        }
        /* each fate was met */
        assert!(seen.iter().all(|&n| n != 0), "{seen:?}");
    }
}
