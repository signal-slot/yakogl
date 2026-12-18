// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The struct-member uniform words of a mediump fragment shader as Mesa
//! reads them (plan #494's contract F-FU1, tests/mali_c1_ffu1.rs). Mesa
//! keeps a struct's float members fp32 and loads each word alone; two
//! loads of words next to each other in the block are joined
//! (`nir_opt_load_store_vectorize`), and only then are their narrowings
//! one `V2F32_TO_V2F16`. Words apart are narrowed alone, the later
//! operand's first (linkage.uniform_struct_vec4_float's `val.b + val.a.x`:
//! `FADD.f32 r0.h0, u2.w0, 0x0.neg` of `val.a.x`, `FADD.f32 r1.h0, u2.w1,
//! 0x0.neg` of `val.b`, then `FADD.v2f16 r0, r1^.h00, r0^.h00`).
//!
//! A chain of dEQP's checks of float, int and bool members (`uniform_api`'s
//! `multiple_nested_structs_arrays`, item fix-c1-ffu1-nested) is
//! [`member_checks`]'s: the mask in Mesa's join tree and order, the float
//! words narrowed in Mesa's joined pairs.

use super::*;

/// The walk's pairs of two struct-member words apart (instr_arith.rs: an
/// `fadd` of two narrowed uniforms, one `f2f16` of two lanes) are split
/// into the two narrowings Mesa has: lane 1's where the pair stood, lane
/// 0's right after it. A chain of member checks of every kind is
/// [`member_checks`]'s instead. Refused as before (`MaliError::FsUniform`):
/// a pair that is a colour lane itself, more pairs than the references
/// have, and a shader that reads a member's word in any other operation.
pub fn split_member_pairs(f: &mut Fs<'_>, m: &Module<'_>) -> Result<(), MaliError> {
    if member_checks(f, m)? {
        return Ok(());
    }
    /* a block dword of a struct's float member (not a built-in's) */
    let member = |d: u16| {
        m.uniforms.iter().any(|u| {
            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && u.name.contains('.')
                && !u.name.starts_with("gl_")
                && super::super::is_float_uniform(u.gl_type)
                && d >= u.dword_off
                && d < u.dword_off + u.dwords.max(1)
        })
    };
    let word = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(u, _) => match f.nir.nodes[u as usize] {
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. } if member(dword) => Some(dword),
            _ => None,
        },
        _ => None,
    };
    /* the narrowings made here; more pairs than a reference has are refused */
    let mut made = [u16::MAX; 4];
    let mut nmade = 0;
    let mut k = 0;
    while k < f.nir.len {
        let p = f.nir.order[k];
        k += 1;
        let NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 2, src: [a, b, _] } = f.nir.nodes[p as usize]
        else {
            continue;
        };
        let (Some(da), Some(db)) = (word(f, a), word(f, b)) else { continue };
        if da.abs_diff(db) == 1 {
            continue;
        }
        if f.colour.is_some_and(|c| c.iter().any(|v| matches!(*v, Val::Lane(n, _) if n == p))) {
            return Err(MaliError::FsUniform);
        }
        let u = Val::Undef;
        f.nir.nodes[p as usize] = NirNode { kind: Kind::Alu(Alu::F2f16), src: [b, u, u], bits: 16, width: 1 };
        let q = f.nir.push_node(NirNode { kind: Kind::Alu(Alu::F2f16), src: [a, u, u], bits: 16, width: 1 })?;
        /* the new node stands right after the pair's, in its block */
        let len = f.nir.len;
        f.nir.order[k..len].rotate_right(1);
        f.nir.block[q as usize] = f.nir.block[p as usize];
        f.origin[q as usize] = f.origin[p as usize];
        f.pass[q as usize] = f.pass[p as usize];
        for id in 0..f.nir.n {
            if id == p as usize || id == q as usize {
                continue;
            }
            for s in f.nir.nodes[id].src.iter_mut() {
                match *s {
                    Val::Lane(n, 0) if n == p => *s = Val::Lane(q, 0),
                    Val::Lane(n, 1) if n == p => *s = Val::Lane(p, 0),
                    _ => {}
                }
            }
        }
        if nmade + 2 > made.len() {
            return Err(MaliError::FsUniform);
        }
        (made[nmade], made[nmade + 1]) = (p, q);
        nmade += 2;
        k += 1;
    }
    /* words apart the walk did not pair, or a member's word read by
     * another operation beside them (one something reads: the walk's own
     * narrowing of each word is left behind, dead): no reference reads
     * them so */
    let read = |f: &Fs<'_>, id: u16| {
        f.colour.is_some_and(|c| c.iter().any(|v| matches!(*v, Val::Lane(n, _) if n == id)))
            || f.nir.order[..f.nir.len]
                .iter()
                .any(|&r| f.nir.nodes[r as usize].src.iter().any(|v| matches!(*v, Val::Lane(n, _) if n == id)))
    };
    let other = f.nir.order[..f.nir.len].iter().any(|&id| {
        !made[..nmade].contains(&id)
            && f.nir.nodes[id as usize].src.iter().any(|&v| word(f, v).is_some())
            && read(f, id)
    });
    if nmade == 0 || other {
        return Err(MaliError::FsUniform);
    }
    Ok(())
}

/// The links one chain of struct-member checks may hold ([`member_checks`]):
/// `uniform_api`'s `multiple_nested_structs_arrays` has 27.
const MAX_LINKS: usize = 32;
/// The literals (a lane's check) of those links.
const MAX_LITS: usize = 4 * MAX_LINKS;
/// The instructions [`check_tree`]'s model makes, the dead included.
const TREE_CAP: usize = 8 * MAX_LINKS;

/// One link of a chain of checks: a float member's operand (`x` of
/// `flt(x, k)`, a [`Fs::narrowed_link`]) or an integer or boolean member's
/// lanes (`lanes` of them from `first`, each `ieq(W, c)`, or the word or
/// its `inot` of a bool).
#[derive(Clone, Copy)]
struct Link {
    /// The float operand, or Undef.
    x: Val,
    /// The float link's kind ([`link_ready`]), or 0.
    kind: u8,
    /// The first lane's literal in [`Lit`]s and the count.
    lit: u8,
    lanes: u8,
    /// Where the link stands in the source: its loads' IR instruction.
    at: u16,
    first: u16,
}

/// One lane's check of an integer or boolean member: the word's node, and
/// `ieq(W, c)` (`int`) or the word (`c` 1) or its `inot` (`c` 0).
#[derive(Clone, Copy)]
struct Lit {
    word: Val,
    dword: u16,
    int: bool,
    c: u32,
}

/// A link's or a join's value as Mesa's late rules leave it, before the
/// compares are made (they stand right before their first reader,
/// `nir_opt_move`): `flt(x, k)` of an fp16 operand, `ieq(w, c)`,
/// `ieq(v, 0)` of a word or a `umax` of words, the `inot` of a value, or
/// a 32-bit boolean made already. `seq` orders two compares made for one
/// reader: their links' order, a vector's lanes `w` first.
#[derive(Clone, Copy)]
enum Pend {
    Flt(Val),
    Ieq(Val, u32),
    Ieq0(Val),
    Not(Val),
    Plain(Val),
}

#[derive(Clone, Copy)]
struct Pv {
    p: Pend,
    seq: u16,
}

/// The join tree of a chain of checks, `result *= compare(...)` link after
/// link: [`Fs::chain_tree`]'s model of the GL front end's optimisation
/// loop with Mesa's four joins of nested selects
/// (nir_opt_algebraic.py:2486-2489): `bcsel(a, bcsel(b, c, d), d)` is
/// `bcsel(iand(a, b), c, d)`, a select whose inner one has its sides
/// swapped `bcsel(iand(a, inot(b)), c, d)`, two swapped ones
/// `bcsel(ior(a, c), b, d)` (still swapped), and a swapped one over a plain
/// one `bcsel(iand(c, inot(a)), d, b)`. A select's sides are swapped when
/// its condition is an `inot` (`bcsel(inot(a), b, c)`, :971: a bool
/// compared with `false`, `inv`), on the pass after it was made, before it
/// joins (the rule stands first). Each node of `nodes`: (0, link, _) a
/// link, (1, a, b) `iand(a, b)`, (2, a, b) `iand(a, inot(b))`, (3, a, b)
/// `ior(a, b)`. Measured against Mesa 26.2.1's NIR of the four
/// `multiple_nested_structs_arrays` programs (NIR_DEBUG of the drm-shim).
/// The root and whether its select is swapped; None past the model's
/// bounds.
fn check_tree(ready: &[u8], inv: &[bool], nodes: &mut [(u8, u8, u8); TREE_CAP]) -> Option<(usize, u8, bool)> {
    const FMUL: u8 = 0;
    const FC: u8 = 1;
    const SEL: u8 = 2;
    const NONE: u16 = u16::MAX;
    #[derive(Clone, Copy)]
    struct I {
        op: u8,
        src: u16,
        link: u8,
        cond: u8,
        d: u16,
        swapped: bool,
        notc: bool,
        removed: bool,
    }
    let n = ready.len();
    if !(2..=MAX_LINKS).contains(&n) || inv.len() != n {
        return None;
    }
    let none = I { op: FMUL, src: NONE, link: 0, cond: 0, d: 0, swapped: false, notc: false, removed: true };
    let mut ins = [none; TREE_CAP];
    let mut order = [0u16; TREE_CAP];
    let (mut nins, mut nord, mut nn) = (0usize, 0usize, 0usize);
    let mut root = NONE;
    for i in 0..n {
        ins[nins] = I { src: root, link: i as u8, removed: false, ..none };
        order[nord] = nins as u16;
        root = nins as u16;
        nins += 1;
        nord += 1;
    }
    let users =
        |ins: &[I; TREE_CAP], nins: usize, x: u16| ins[..nins].iter().filter(|v| !v.removed && v.src == x).count();
    let mut wl = [(0u16, false); 4 * TREE_CAP];
    for pass in 1..=16u8 {
        loop {
            let mut gone = false;
            for j in 0..nins {
                if !ins[j].removed && j as u16 != root && users(&ins, nins, j as u16) == 0 {
                    ins[j].removed = true;
                    gone = true;
                }
            }
            if !gone {
                break;
            }
        }
        for v in ins[..nins].iter_mut() {
            v.d = 0;
        }
        let mut fresh = 1u16;
        let (mut head, mut tail) = (0usize, 0usize);
        for &j in order[..nord].iter().rev() {
            if !ins[j as usize].removed {
                wl[tail] = (j, false);
                tail += 1;
            }
        }
        while head < tail {
            let (x, pushed) = wl[head];
            head += 1;
            let v = ins[x as usize];
            if v.removed {
                continue;
            }
            let at = order[..nord].iter().position(|&o| o == x)?;
            let mut made = [NONE; 2];
            let new = match v.op {
                FMUL if ready[v.link as usize] <= pass => {
                    if nins + 2 > TREE_CAP || nn >= TREE_CAP {
                        return None;
                    }
                    nodes[nn] = (0, v.link, 0);
                    ins[nins] = I { op: FC, src: v.src, removed: false, ..none };
                    ins[nins + 1] = I {
                        op: SEL,
                        src: nins as u16,
                        cond: nn as u8,
                        d: fresh,
                        notc: inv[v.link as usize],
                        removed: false,
                        ..none
                    };
                    nn += 1;
                    fresh += 1;
                    made = [nins as u16, nins as u16 + 1];
                    nins += 2;
                    nins as u16 - 1
                }
                FC if !pushed => v.src,
                /* `bcsel(inot(a), b, c)` is `bcsel(a, c, b)` */
                SEL if v.notc => {
                    if nins + 1 > TREE_CAP {
                        return None;
                    }
                    ins[nins] = I { swapped: !v.swapped, notc: false, ..v };
                    made = [nins as u16, NONE];
                    nins += 1;
                    nins as u16 - 1
                }
                SEL if v.src != NONE => {
                    let y = ins[v.src as usize];
                    if y.op != SEL || y.removed || y.notc || users(&ins, nins, v.src) != 1 || y.d != v.d {
                        continue;
                    }
                    if nins + 1 > TREE_CAP || nn >= TREE_CAP || nn > u8::MAX as usize {
                        return None;
                    }
                    let (a, b) = (v.cond, y.cond);
                    let (node, swapped) = match (v.swapped, y.swapped) {
                        (false, false) => ((1, a, b), false),
                        (false, true) => ((2, a, b), false),
                        (true, true) => ((3, a, b), true),
                        (true, false) => ((2, b, a), false),
                    };
                    nodes[nn] = node;
                    ins[nins] = I { op: SEL, src: y.src, cond: nn as u8, d: v.d, swapped, removed: false, ..none };
                    nn += 1;
                    made = [nins as u16, NONE];
                    nins += 1;
                    nins as u16 - 1
                }
                _ => continue,
            };
            /* the new instructions stand before the one they replace */
            let k = made.iter().filter(|&&m| m != NONE).count();
            if nord + k > TREE_CAP {
                return None;
            }
            order.copy_within(at..nord, at + k);
            for (o, &m) in order[at..at + k].iter_mut().zip(made.iter().filter(|&&m| m != NONE)) {
                *o = m;
            }
            nord += k;
            for j in 0..nins {
                if !ins[j].removed && ins[j].src == x {
                    ins[j].src = new;
                    if ins[j].op != FC {
                        if tail >= wl.len() {
                            return None;
                        }
                        wl[tail] = (j as u16, true);
                        tail += 1;
                    }
                }
            }
            if root == x {
                root = new;
            }
            ins[x as usize].removed = true;
        }
        let r = ins[root as usize];
        if r.op == SEL && r.src == NONE && !r.notc {
            return Some((nn, r.cond, r.swapped));
        }
    }
    None
}

/// A chain of dEQP's checks of struct members of every kind, `result *=
/// compare_T(u.m, K)` member after member (`uniform_api`'s
/// `multiple_nested_structs_arrays`): float members narrowed and checked
/// by `abs(u - K) < 0.05`, int and ivec4 members by `==`, bool and bvec4
/// members by `==` of a constant. The walk builds the colour's mask in an
/// association of its own; Mesa's is [`check_tree`]'s, and its late rules
/// then fold the joins: `iand(flt(a, k), flt(b, k))` is `flt(fmax(a, b),
/// k)` (nir_opt_algebraic.py:1160), `iand(ieq(a, 0), ieq(b, 0))` is
/// `ieq(umax(a, b), 0)` (:1383) and `iand(inot(a), inot(b))` is
/// `inot(ior(a, b))` (:1783). A vector member's lanes join `w` first
/// (`(((w & z) & y) & x)`, as the walk builds them). Mesa's order is the
/// links' order, each join right after the link that completes it, a
/// compare right before its first reader (`nir_opt_move`), two of one
/// reader in their links' order. The float members' words are then
/// narrowed in Mesa's joined pairs ([`member_words`], [`pair_members16`]).
/// False: not such a chain (the colour's mask has another node, a lane is
/// missing, past the model's bounds).
fn member_checks(f: &mut Fs<'_>, m: &Module<'_>) -> Result<bool, MaliError> {
    let Some(c) = f.colour else { return Ok(false) };
    /* the colour: `vec4(r, r, r, 1.0)`, `r` the `b2f` of the mask, or (a
     * varying's lane the link did not fold) its select of the lane */
    if c[0] != c[1] || c[0] != c[2] || c[3] != Val::Const(0x3f80_0000) {
        return Ok(false);
    }
    let Val::Lane(cn, 0) = c[0] else { return Ok(false) };
    let cnode = f.nir.nodes[cn as usize];
    let root = match cnode {
        NirNode { kind: Kind::Alu(Alu::B2f), src: [r, ..], .. } => r,
        NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, src: [r, Val::Lane(..), Val::Const(0)], .. } => r,
        _ => return Ok(false),
    };
    let Val::Lane(rn, 0) = root else { return Ok(false) };
    if f.nir.nodes[rn as usize].bits != 32 {
        return Ok(false);
    }
    /* the member rows the words are in */
    let row = |d: u16| {
        m.uniforms.iter().position(|u| {
            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && u.name.contains('.')
                && !u.name.starts_with("gl_")
                && d >= u.dword_off
                && d < u.dword_off + u.dwords.max(1)
        })
    };
    /* (row, element, lane, the element's lanes) of a word */
    let place = |d: u16| -> Option<(usize, u16, u16, u16)> {
        let k = row(d)?;
        let u = &m.uniforms[k];
        let (stride, comps) = match nir::array_element(u) {
            Some(e) => e,
            None if u.array_len > 1 => return None,
            None => (u.dwords.max(1), u.dwords.max(1)),
        };
        let off = d - u.dword_off;
        (off % stride < comps).then_some((k, off / stride, off % stride, comps))
    };
    let word = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(n, 0) => match f.nir.nodes[n as usize] {
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. } => Some(dword),
            _ => None,
        },
        _ => None,
    };
    let none_lit = Lit { word: Val::Undef, dword: 0, int: false, c: 0 };
    let mut lits = [none_lit; MAX_LITS];
    let mut nlits = 0usize;
    let mut floats = [Val::Undef; MAX_LINKS];
    let mut nfloats = 0usize;
    let mut k16 = None;
    /* the literals of the mask: a stack of (value, negated) */
    let mut stack = [(Val::Undef, false); 2 * MAX_LITS];
    let mut top = 1usize;
    stack[0] = (root, false);
    while top > 0 {
        top -= 1;
        let (v, neg) = stack[top];
        let mut push = |x: Val, n: bool| {
            if top < stack.len() {
                stack[top] = (x, n);
                top += 1;
                true
            } else {
                false
            }
        };
        let mut lit = |l: Lit| {
            if nlits < lits.len() {
                lits[nlits] = l;
                nlits += 1;
                true
            } else {
                false
            }
        };
        if let Some(d) = word(f, v) {
            /* a bool word, or its `inot` */
            if !row(d).is_some_and(|k| bool_row(m.uniforms[k].gl_type)) {
                return Ok(false);
            }
            if !lit(Lit { word: v, dword: d, int: false, c: u32::from(!neg) }) {
                return Ok(false);
            }
            continue;
        }
        let Some((op, src)) = f.alu_of(v) else { return Ok(false) };
        let ok = match (op, neg) {
            (Alu::Iand, false) | (Alu::Ior, true) => push(src[1], neg) && push(src[0], neg),
            (Alu::Inot, _) => push(src[0], !neg),
            (Alu::Icmp(Cmpf::Eq), false) => match (word(f, src[0]), src[1]) {
                (Some(d), _) if !row(d).is_some_and(|k| int_row(m.uniforms[k].gl_type)) => false,
                (Some(d), Val::Const(c)) => lit(Lit { word: src[0], dword: d, int: true, c }),
                /* `ieq(umax(a, b), 0)`: each word 0 */
                (None, Val::Const(0)) => {
                    let mut ok = true;
                    let mut t = [src[0]; MAX_LITS];
                    let mut nt = 1usize;
                    let mut ws = [none_lit; 16];
                    let mut nw = 0usize;
                    while nt > 0 && ok {
                        nt -= 1;
                        let x = t[nt];
                        if let Some(d) = word(f, x).filter(|&d| row(d).is_some_and(|k| int_row(m.uniforms[k].gl_type)))
                        {
                            ok = nw < ws.len();
                            if ok {
                                ws[nw] = Lit { word: x, dword: d, int: true, c: 0 };
                                nw += 1;
                            }
                        } else if let Some((Alu::Umax, s)) = f.alu_of(x) {
                            ok = nt + 2 <= t.len();
                            if ok {
                                t[nt] = s[1];
                                t[nt + 1] = s[0];
                                nt += 2;
                            }
                        } else {
                            ok = false;
                        }
                    }
                    ok && ws[..nw].iter().all(|&l| lit(l))
                }
                _ => false,
            },
            (Alu::I2i32, false) => match f.alu_of(src[0]) {
                Some((Alu::Fcmp(Cmpf::Lt), [x, k @ Val::Const(_), _])) if k16.is_none_or(|q| q == k) => {
                    k16 = Some(k);
                    /* the fmax tree of float links */
                    let mut t = [x; MAX_LINKS];
                    let mut nt = 1usize;
                    let mut ok = true;
                    while nt > 0 && ok {
                        nt -= 1;
                        let y = t[nt];
                        if f.narrowed_link(y).is_some() && f.link_bare(y).is_some() && one_element(f, y, &place) {
                            ok = nfloats < floats.len();
                            if ok {
                                floats[nfloats] = y;
                                nfloats += 1;
                            }
                        } else if let Some((Alu::Fmax, s)) = f.alu_of(y) {
                            ok = nt + 2 <= t.len();
                            if ok {
                                t[nt] = s[1];
                                t[nt + 1] = s[0];
                                nt += 2;
                            }
                        } else {
                            ok = false;
                        }
                    }
                    ok
                }
                _ => false,
            },
            _ => false,
        };
        if !ok {
            return Ok(false);
        }
    }
    /* the links: each float operand one, the literals grouped by their
     * member's element */
    let nolink = Link { x: Val::Undef, kind: 0, lit: 0, lanes: 0, at: 0, first: 0 };
    let mut links = [nolink; MAX_LINKS];
    let mut nl = 0usize;
    /* the IR instruction of a link's first load */
    let load_at = |f: &Fs<'_>, d: u16| {
        f.nir.order[..f.nir.len]
            .iter()
            .find(|&&id| matches!(f.nir.nodes[id as usize].kind, Kind::Uniform { dword, .. } if dword == d))
            .map(|&id| f.origin[id as usize])
    };
    for &x in &floats[..nfloats] {
        let (Some(kind), Some(d)) = (f.narrowed_link(x), first_word(f, x)) else { return Ok(false) };
        if link_ready(kind).is_none() || nl >= MAX_LINKS {
            return Ok(false);
        }
        let Some(at) = load_at(f, d) else { return Ok(false) };
        links[nl] = Link { x, kind, at, first: d, ..nolink };
        nl += 1;
    }
    /* the literals by dword, then each element's lanes together */
    lits[..nlits].sort_unstable_by_key(|l| l.dword);
    let mut i = 0usize;
    while i < nlits {
        let Some((k, e, _, comps)) = place(lits[i].dword) else { return Ok(false) };
        let int = lits[i].int;
        let mut j = i;
        while j < nlits && place(lits[j].dword).is_some_and(|p| p.0 == k && p.1 == e) {
            /* each lane once, in order, all of one kind */
            if lits[j].int != int || place(lits[j].dword).map(|p| p.2) != Some((j - i) as u16) {
                return Ok(false);
            }
            j += 1;
        }
        if (j - i) as u16 != comps || nl >= MAX_LINKS {
            return Ok(false);
        }
        let Some(at) = load_at(f, lits[i].dword) else { return Ok(false) };
        links[nl] = Link { lit: i as u8, lanes: comps as u8, at, first: lits[i].dword, ..nolink };
        nl += 1;
        i = j;
    }
    let links = &mut links[..nl];
    links.sort_unstable_by_key(|l| (l.at, l.first));
    /* a chain of float members alone is [`member_chain`]'s */
    if links.iter().all(|l| l.kind != 0) || links.iter().all(|l| l.kind == 0) {
        return Ok(false);
    }
    let mut ready = [0u8; MAX_LINKS];
    let mut inv = [false; MAX_LINKS];
    for (i, l) in links.iter().enumerate() {
        ready[i] = if l.kind != 0 { link_ready(l.kind).unwrap_or(u8::MAX) } else { 1 };
        /* a bool compared with `false`: `inot(w)`, a select swapped */
        inv[i] = l.kind == 0 && l.lanes == 1 && !lits[l.lit as usize].int && lits[l.lit as usize].c == 0;
    }
    let mut tree = [(0u8, 0u8, 0u8); TREE_CAP];
    let Some((nn, troot, swapped)) = check_tree(&ready[..nl], &inv[..nl], &mut tree) else { return Ok(false) };
    if swapped {
        return Ok(false);
    }
    let Some(Val::Const(k)) = k16 else { return Ok(false) };
    let tree = &tree[..nn];
    /* the order: the nodes before the colour's, the links' and joins'
     * nodes, then the rest. The old mask's nodes go; a float link's own
     * nodes and the words stay, placed with their link */
    let (place_at, pass, block) = (f.origin[cn as usize], f.pass[cn as usize], f.nir.block[cn as usize]);
    let len = f.nir.len;
    let mut out = [0u16; MAX_NODES];
    let mut nout = 0usize;
    let mut under = [0u64; MAX_NODES.div_ceil(64)];
    let mark = |set: &mut [u64; MAX_NODES.div_ceil(64)], id: u16| set[id as usize / 64] |= 1 << (id % 64);
    let marked = |set: &[u64; MAX_NODES.div_ceil(64)], id: u16| set[id as usize / 64] >> (id % 64) & 1 != 0;
    /* the old mask: every node under the root */
    let mut old = [0u64; MAX_NODES.div_ceil(64)];
    mark(&mut old, rn);
    for &id in f.nir.order[..len].iter().rev() {
        if !marked(&old, id) {
            continue;
        }
        for v in f.nir.nodes[id as usize].src {
            if let Val::Lane(n, _) | Val::Pair(n, _) = v {
                mark(&mut old, n);
            }
        }
    }
    /* the nodes before the colour's that are not the mask's */
    let cpos = f.nir.order[..len].iter().position(|&id| id == cn).ok_or(MaliError::Defect(Defect::IrIndex))?;
    for &id in &f.nir.order[..cpos] {
        if !marked(&old, id) {
            out[nout] = id;
            nout += 1;
        }
    }
    let start = nout;
    let mut val = [Pv { p: Pend::Plain(Val::Undef), seq: 0 }; TREE_CAP];
    let mut done = [false; TREE_CAP];
    {
        let mut b = Builder { f: &mut *f, out: &mut out, nout: &mut nout, k: Val::Const(k), place_at, pass, block };
        for (li, l) in links.iter().enumerate() {
            let seq = (li as u16) << 3;
            /* the link's own nodes: a float operand's tree, a word */
            let v = if l.kind != 0 {
                let mut sub = [0u64; MAX_NODES.div_ceil(64)];
                if let Val::Lane(n, _) = l.x {
                    mark(&mut sub, n);
                }
                for &id in b.f.nir.order[..len].iter().rev() {
                    if marked(&sub, id) {
                        for v in b.f.nir.nodes[id as usize].src {
                            if let Val::Lane(n, _) | Val::Pair(n, _) = v {
                                mark(&mut sub, n);
                            }
                        }
                    }
                }
                for q in 0..len {
                    let id = b.f.nir.order[q];
                    if marked(&sub, id) && !marked(&under, id) {
                        mark(&mut under, id);
                        b.place(id);
                    }
                }
                Pv { p: Pend::Flt(l.x), seq }
            } else {
                let ls = &lits[l.lit as usize..l.lit as usize + l.lanes as usize];
                for lt in ls {
                    if let Val::Lane(n, _) = lt.word {
                        if !marked(&under, n) {
                            mark(&mut under, n);
                            b.place(n);
                        }
                    }
                }
                /* `w` first: (((w & z) & y) & x) */
                let lane = |q: usize| {
                    let lt = ls[q];
                    let s = seq + (ls.len() - 1 - q) as u16;
                    match (lt.int, lt.c) {
                        (true, 0) => Pv { p: Pend::Ieq0(lt.word), seq: s },
                        (true, c) => Pv { p: Pend::Ieq(lt.word, c), seq: s },
                        /* a bool `== false` alone: its select swapped, the
                         * word its condition */
                        (false, 0) if ls.len() > 1 => Pv { p: Pend::Not(lt.word), seq: s },
                        (false, _) => Pv { p: Pend::Plain(lt.word), seq: s },
                    }
                };
                let mut v = lane(ls.len() - 1);
                for q in (0..ls.len() - 1).rev() {
                    v = b.and(v, lane(q))?;
                }
                v
            };
            let leaf =
                tree.iter().position(|t| t.0 == 0 && t.1 as usize == li).ok_or(MaliError::Defect(Defect::IrIndex))?;
            val[leaf] = v;
            done[leaf] = true;
            /* the joins this link completes, the inner first */
            for j in 0..nn {
                let (op, a, c) = tree[j];
                if op == 0 || done[j] || !done[a as usize] || !done[c as usize] {
                    continue;
                }
                let (x, y) = (val[a as usize], val[c as usize]);
                val[j] = match op {
                    1 => b.and(x, y)?,
                    2 => {
                        let ny = b.neg(y)?;
                        b.and(x, ny)?
                    }
                    _ => {
                        let (mx, my) = b.mat2(x, y)?;
                        Pv { p: Pend::Plain(b.alu(Alu::Ior, mx, my, 32)?), seq: x.seq.min(y.seq) }
                    }
                };
                done[j] = true;
            }
        }
        if !done[troot as usize] {
            return Err(MaliError::Defect(Defect::IrIndex));
        }
        let r = b.mat(val[troot as usize])?;
        b.f.nir.nodes[cn as usize].src[0] = r;
    }
    /* the colour's node and the nodes after it */
    for &id in &f.nir.order[cpos..len] {
        if !marked(&old, id) || id == cn {
            out[nout] = id;
            nout += 1;
        }
    }
    f.nir.order[..nout].copy_from_slice(&out[..nout]);
    f.nir.len = nout;
    for &id in &out[start..nout] {
        if id != cn {
            f.origin[id as usize] = place_at;
            f.pass[id as usize] = pass;
        }
    }
    /* the float members' words in Mesa's packed block, paired
     * ([`pair_members16`], as a chain of float members is at selection,
     * where its checks' constants are fp16 halves already: they are here,
     * and a check left one lane gets its exact fp32 bits back, which the
     * pairing at selection narrows again, [`vectorize16`]) */
    let check = |f: &Fs<'_>, id: u16| match f.nir.nodes[id as usize] {
        NirNode { kind: Kind::Alu(Alu::Fadd), bits: 16, width: 1, src: [x, Val::Const(c), _] } => {
            f.narrowed_uniform(x).is_some().then_some(c)
        }
        _ => None,
    };
    let mut halved = [0u64; MAX_NODES.div_ceil(64)];
    for q in start..nout {
        let id = f.nir.order[q];
        if let Some(c) = check(f, id) {
            let h = super::super::select::f16_rtne(c).ok_or(MaliError::Fp16Inexact)?;
            f.nir.nodes[id as usize].src[1] = Val::Const(u32::from(h));
            mark(&mut halved, id);
        }
    }
    member_words(m, f);
    pair_members16(f)?;
    /* (a joined check's second node is dead, out of the order, and is
     * narrowed too) */
    for id in 0..f.nir.n as u16 {
        if let NirNode { kind: Kind::Alu(Alu::Fadd), width: 1, src: [_, Val::Const(h), _], .. } =
            f.nir.nodes[id as usize]
        {
            if marked(&halved, id) {
                f.nir.nodes[id as usize].src[1] = Val::Const(mesa_fold::f16_to_f32(h as u16).to_bits());
            }
        }
    }
    Ok(true)
}

/// `gl_type` is a bool or bvec.
fn bool_row(gl_type: u16) -> bool {
    matches!(u32::from(gl_type), GL_BOOL | GL_BOOL_VEC2 | GL_BOOL_VEC3 | GL_BOOL_VEC4)
}

/// `gl_type` is an int or ivec.
fn int_row(gl_type: u16) -> bool {
    matches!(u32::from(gl_type), GL_INT | GL_INT_VEC2 | GL_INT_VEC3 | GL_INT_VEC4)
}

/// The front-end dword of the first word under float link `x`.
fn first_word(f: &Fs<'_>, x: Val) -> Option<u16> {
    let mut best = None::<u16>;
    let mut t = [x; 64];
    let mut nt = 1usize;
    while nt > 0 {
        nt -= 1;
        let Val::Lane(n, _) = t[nt] else { continue };
        let nd = f.nir.nodes[n as usize];
        match nd.kind {
            Kind::Uniform { dword, .. } => best = Some(best.map_or(dword, |b| b.min(dword))),
            Kind::Alu(op) => {
                for &s in &nd.src[..op.arity()] {
                    if nt < t.len() {
                        t[nt] = s;
                        nt += 1;
                    }
                }
            }
            _ => {}
        }
    }
    best
}

/// Every word under float link `x` is a lane of one member's element (an
/// `fmax` of two elements of a float array is two links, not a `vec2`).
fn one_element(f: &Fs<'_>, x: Val, place: &dyn Fn(u16) -> Option<(usize, u16, u16, u16)>) -> bool {
    let mut at = None;
    let mut t = [x; 64];
    let mut nt = 1usize;
    while nt > 0 {
        nt -= 1;
        let Val::Lane(n, _) = t[nt] else { continue };
        let nd = f.nir.nodes[n as usize];
        match nd.kind {
            Kind::Uniform { dword, .. } => {
                let Some((k, e, ..)) = place(dword) else { return false };
                if at.is_some_and(|p| p != (k, e)) {
                    return false;
                }
                at = Some((k, e));
            }
            Kind::Alu(op) => {
                for &s in &nd.src[..op.arity()] {
                    if nt >= t.len() {
                        return false;
                    }
                    t[nt] = s;
                    nt += 1;
                }
            }
            _ => {}
        }
    }
    at.is_some()
}

/// [`member_checks`]'s builder: the nodes it makes, appended to `out` in
/// the order made.
struct Builder<'a, 's> {
    f: &'a mut Fs<'s>,
    out: &'a mut [u16; MAX_NODES],
    nout: &'a mut usize,
    /// The bound of the float checks (`0.05` as fp16).
    k: Val,
    place_at: u16,
    pass: u8,
    block: u8,
}

impl Builder<'_, '_> {
    /// Node `id` (made before) next in the order.
    fn place(&mut self, id: u16) {
        self.out[*self.nout] = id;
        *self.nout += 1;
    }

    /// A node of `op` on `a` and `b` (Undef for a unary one), next in the
    /// order.
    fn alu(&mut self, op: Alu, a: Val, b: Val, bits: u8) -> Result<Val, MaliError> {
        let id = self.f.nir.push_node(NirNode { kind: Kind::Alu(op), src: [a, b, Val::Undef], bits, width: 1 })?;
        self.f.nir.len -= 1;
        self.f.nir.block[id as usize] = self.block;
        self.f.origin[id as usize] = self.place_at;
        self.f.pass[id as usize] = self.pass;
        if *self.nout >= self.out.len() {
            return Err(MaliError::TooManyValues);
        }
        self.place(id);
        Ok(Val::Lane(id, 0))
    }

    /// The 32-bit boolean of `v`, its compare made now.
    fn mat(&mut self, v: Pv) -> Result<Val, MaliError> {
        let u = Val::Undef;
        match v.p {
            Pend::Flt(x) => {
                let m = self.alu(Alu::Fcmp(Cmpf::Lt), x, self.k, 16)?;
                self.alu(Alu::I2i32, m, u, 32)
            }
            Pend::Ieq(w, c) => self.alu(Alu::Icmp(Cmpf::Eq), w, Val::Const(c), 32),
            Pend::Ieq0(w) => self.alu(Alu::Icmp(Cmpf::Eq), w, Val::Const(0), 32),
            Pend::Not(w) => self.alu(Alu::Inot, w, u, 32),
            Pend::Plain(w) => Ok(w),
        }
    }

    /// `x` and `y` made, the earlier link's compare first.
    fn mat2(&mut self, x: Pv, y: Pv) -> Result<(Val, Val), MaliError> {
        if y.seq < x.seq {
            let my = self.mat(y)?;
            Ok((self.mat(x)?, my))
        } else {
            let mx = self.mat(x)?;
            Ok((mx, self.mat(y)?))
        }
    }

    /// `iand(x, y)` as Mesa's late rules leave it.
    fn and(&mut self, x: Pv, y: Pv) -> Result<Pv, MaliError> {
        let seq = x.seq.min(y.seq);
        let p = match (x.p, y.p) {
            (Pend::Flt(a), Pend::Flt(b)) => Pend::Flt(self.alu(Alu::Fmax, a, b, 16)?),
            (Pend::Ieq0(a), Pend::Ieq0(b)) => Pend::Ieq0(self.alu(Alu::Umax, a, b, 32)?),
            (Pend::Not(a), Pend::Not(b)) => Pend::Not(self.alu(Alu::Ior, a, b, 32)?),
            _ => {
                let (a, b) = self.mat2(x, y)?;
                Pend::Plain(self.alu(Alu::Iand, a, b, 32)?)
            }
        };
        Ok(Pv { p, seq })
    }

    /// `inot(v)`.
    fn neg(&mut self, v: Pv) -> Result<Pv, MaliError> {
        let p = match v.p {
            Pend::Not(w) => Pend::Plain(w),
            Pend::Plain(w) => Pend::Not(w),
            _ => Pend::Not(self.mat(v)?),
        };
        Ok(Pv { p, seq: v.seq })
    }
}
