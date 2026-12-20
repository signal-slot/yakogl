// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The words of a 16-bit constant vector wider than 32 bits, read beside a
//! uniform: moved into a register as Mesa 26.2.1's `bi_opt_copy_prop`
//! leaves them, not pushed to the FAU.
//!
//! Mesa selects a constant source of at most 32 bits as an immediate
//! (`bi_src_index`, compiler.h:1431-1445). A wider one, a mediump `vec3` or
//! `vec4` of halves (`lower_precision`'s constant, after
//! `nir_opt_shrink_vectors` reused its equal lanes, nir_opt_shrink_vectors.c:
//! 429-484), is a `load_const` of its own: `bi_emit_load_const` makes one
//! `MOV.i32` of each 32-bit word and a `COLLECT` of them
//! (bifrost_compile.c:2240-2256), where `nir_opt_move` left the `load_const`,
//! right before its first user (bifrost_nir.c:375-381). The reader's
//! extract of a word is a move that `bi_opt_word_prop` propagates, unless
//! the reader already reads a FAU word: a constant replacement is not taken
//! by an instruction that `bi_reads_fau` (bi_opt_copy_prop.c:88-94). The
//! move then stays, `va_lower_mov_imm`'s `IADD_IMM.i32 rN, 0x0, #word`, and
//! the word takes no FAU slot. The walk folds every constant into its
//! reader; this pass puts the moves back for the readers Mesa keeps them
//! for:
//!
//! - deqp_colourpair_rnd_fs_ck_madd, `b * vec4(0.25, 1, -1, -2)` of a
//!   mediump uniform: `IADD_IMM.i32 r1, 0x0, #0x3C003400`, `IADD_IMM.i32
//!   r2, 0x0, #0xC000BC00`, then `FMA.v2f16 r2, u2.w1, r2^, 0x0.neg`;
//! - deqp_ctrlflow_fs_ivec_ne_comb12 (and deqp_intval3_rsg_cond12_fs, the
//!   same fragment shader), `h * g + vec4(-5.0, f, -1.5, e)`: Mesa's NIR
//!   has the addend's `load_const` (`%13`) before the product's (`%14`),
//!   both right before the two `ffma` of their pairs, so the moves are
//!   `#0x4400C500`, `#0xC600BE00`, `#0x3C00BD00`, `#0xB8003400` before
//!   `FMA.v2f16 r1, u2.w0, r3^, r1^`.
//!
//! What is recorded: a front-end value whose lanes the walk left constants
//! ([`Fs::ir_vals`]; the front end builds a constant vector through a
//! local, which Mesa's `nir_opt_constant_folding` makes a `load_const`),
//! that only ALU operations read, and whose lanes they read (the union of
//! their swizzles over their widths) hold more than two distinct fp16
//! values. Its words are those values in component order, two to a word,
//! as `bi_emit_load_const` packs them. Only a 16-bit pair reads such a
//! word: Mesa's late `nir_lower_load_const_to_scalar` and folding leave an
//! fp32 lane its own scalar `load_const`, an immediate
//! (bifrost_nir.c:1279-1283). A
//! reader is a source of one of those words (`H01`, the 16-bit operand of
//! a 16-bit operation), not a staging source, of an instruction that reads
//! a uniform at an earlier source or a special value at any source: the
//! pushed uniform reaches its users as moves that the same walk of
//! `bi_opt_word_prop` replaces source by source (opt.rs `reads_fau`), so a
//! uniform after the constant is not FAU yet when the constant's source is
//! reached. The moves of the words read that way go before the first
//! instruction that reads any word of the constant; the other words'
//! moves are dead in Mesa (`bi_opt_dce`). Two constants first read by the
//! same instruction go in the order comb12 measured: the later source's
//! first (the fused addend's before the product's). A constant whose
//! readers lie in more than one block is left to the walk (no reference
//! shows one).

use super::*;

/// The wide constants one program records; past it, the rest are left to
/// the walk.
const MAX_WIDE: usize = 16;

/// The front-end values one program reads as constant vectors that a scan
/// follows (their read lanes); past it, nothing is moved.
const MAX_SEEN: usize = 64;

/// One wide constant: its words in component order.
#[derive(Clone, Copy, Default)]
struct Wide {
    words: [u32; 2],
    n: u8,
}

/// A front-end value whose lanes the walk left constants: the lanes the
/// ALU operations read, and whether anything else reads it.
#[derive(Clone, Copy)]
struct Seen {
    val: ir::ValueId,
    mask: u8,
    other: bool,
}

/// Lanes `swz[..w]` of front-end value `v` as the walk left them, when
/// each is a constant.
fn const_lanes(f: &Fs<'_>, v: ir::ValueId, swz: &[u8]) -> bool {
    f.ir_vals.get(v.0 as usize).is_some_and(|l| swz.iter().all(|&c| matches!(l[c as usize & 3], Val::Const(_))))
}

/// The wide constants of the walk (the module's text above), in
/// front-end order; `None` when there are more than the tables hold.
fn wide_constants(f: &Fs<'_>, m: &Module<'_>) -> Option<([Wide; MAX_WIDE], usize)> {
    let mut seen = [Seen { val: ir::ValueId(0), mask: 0, other: false }; MAX_SEEN];
    let mut ns = 0;
    for (i, op) in m.instrs.iter().enumerate() {
        if f.ir_live.get(i) != Some(&true) {
            continue;
        }
        let lanes = usize::from(m.comps_of(ir::ValueId(i as u32))).min(4);
        let alu = matches!(op, ir::Op::Alu(..));
        let mut full = false;
        op.for_each_src(|s| {
            let at = seen[..ns].iter().position(|e| e.val == s.val);
            let read = &s.swizzle[..lanes];
            if at.is_none() && !(alu && const_lanes(f, s.val, read)) {
                return;
            }
            let at = match at {
                Some(at) => at,
                None if ns < MAX_SEEN => {
                    seen[ns] = Seen { val: s.val, mask: 0, other: false };
                    ns += 1;
                    ns - 1
                }
                None => {
                    full = true;
                    return;
                }
            };
            if alu && const_lanes(f, s.val, read) {
                for &c in read {
                    seen[at].mask |= 1 << (c & 3);
                }
            } else {
                seen[at].other = true;
            }
        });
        if full {
            return None;
        }
    }
    let mut out = [Wide::default(); MAX_WIDE];
    let mut n = 0;
    for e in seen[..ns].iter().filter(|e| !e.other && e.mask != 0) {
        let Some(l) = f.ir_vals.get(e.val.0 as usize) else { continue };
        /* `opt_shrink_vectors_load_const`: the read lanes, an equal value
         * reused */
        let mut vals = [0u16; 4];
        let mut nv = 0;
        let mut exact = true;
        for (k, v) in l.iter().enumerate() {
            if e.mask & 1 << k == 0 {
                continue;
            }
            let Val::Const(bits) = *v else { continue };
            let Some(h) = super::super::select::f16_rtne(bits) else {
                exact = false;
                break;
            };
            if !vals[..nv].contains(&h) {
                vals[nv] = h;
                nv += 1;
            }
        }
        if !exact || nv <= 2 {
            continue;
        }
        if n == MAX_WIDE {
            return None;
        }
        let half = |k: usize| if k < nv { u32::from(vals[k]) } else { 0 };
        out[n] = Wide { words: [half(0) | half(1) << 16, half(2) | half(3) << 16], n: nv.div_ceil(2) as u8 };
        n += 1;
    }
    Some((out, n))
}

/// `bi_reads_fau` as `bi_opt_word_prop` sees it at source `s` (opt.rs
/// `reads_fau`): a special value at any source, a uniform at an earlier
/// one that is no staging source.
fn reads_fau(i: &Ins, s: usize) -> bool {
    i.srcs().iter().enumerate().any(|(t, x)| match x.idx {
        Idx::Special(..) => true,
        Idx::Ubo { .. } | Idx::Uniform(_) => t < s && !i.is_staging_src(t),
        _ => false,
    })
}

/// Word `k` of `w` read at source `s` of `i` through a move: `Some(k)` when
/// the source is a reader the module's text describes.
fn moved_word(w: &Wide, i: &Ins, s: usize) -> Option<usize> {
    let src = i.src[s];
    let Idx::Const(c) = src.idx else { return None };
    let bits = super::super::bir::src_info(i.op, s).bits;
    if i.op == Op::Phi || src.swz != Swz::H01 || i.is_staging_src(s) || bits != 16 {
        return None;
    }
    let k = w.words[..w.n as usize].iter().position(|&x| x == c)?;
    reads_fau(i, s).then_some(k)
}

/// The first instruction that reads a word of `w` in any form, and its
/// latest source that does.
fn first_reader(p: &Prog<'_>, w: &Wide) -> Option<(usize, usize)> {
    let words = &w.words[..w.n as usize];
    p.as_slice().iter().enumerate().find_map(|(at, i)| {
        let s = i.srcs().iter().rposition(|x| matches!(x.idx, Idx::Const(c) if words.contains(&c)))?;
        Some((at, s))
    })
}

/// The moves of the words of the 16-bit wide constants of `m` that an
/// instruction reading a FAU word reads (the module's text). Runs on the
/// fragment walk's program after its selection, before `push_ubo`.
pub fn move_wide_constants(p: &mut Prog<'_>, f: &Fs<'_>, m: &Module<'_>) -> Result<(), MaliError> {
    let Some((wide, n)) = wide_constants(f, m) else { return Ok(()) };
    /* each constant's first reader; a later source's constant first at a
     * shared one */
    let mut order = [(0usize, 0usize, 0usize); MAX_WIDE];
    let mut no = 0;
    for (k, w) in wide[..n].iter().enumerate() {
        if let Some((at, s)) = first_reader(p, w) {
            order[no] = (at, usize::MAX - s, k);
            no += 1;
        }
    }
    order[..no].sort_unstable();
    for &(_, _, k) in &order[..no] {
        let w = &wide[k];
        let Some((first, _)) = first_reader(p, w) else { continue };
        let block = p.ins[first].block;
        let mut need = [false; 2];
        let mut apart = false;
        for i in &p.as_slice()[first..] {
            for s in 0..i.ns as usize {
                if let Some(j) = moved_word(w, i, s) {
                    need[j] = true;
                    apart |= i.block != block;
                }
            }
        }
        if apart || !need.contains(&true) {
            continue;
        }
        let mut reg = [0u16; 2];
        let mut at = first;
        for j in (0..w.n as usize).filter(|&j| need[j]) {
            reg[j] = p.temp()?;
            p.insert(at, Ins::new(Op::MovI32, &[Dest::ssa(reg[j])], &[Src::of(Idx::Const(w.words[j]))]))?;
            at += 1;
        }
        for x in at..p.n {
            for s in 0..p.ins[x].ns as usize {
                if let Some(j) = moved_word(w, &p.ins[x], s) {
                    p.ins[x].src[s].idx = Idx::Ssa(reg[j], 0);
                }
            }
        }
    }
    Ok(())
}
