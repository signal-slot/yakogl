// SPDX-License-Identifier: Apache-2.0 AND MIT
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
// SPDX-FileCopyrightText: 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_move.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_lower_viewport_transform.c
// Upstream: Mesa 26.2.1 src/compiler/nir/nir_opt_algebraic.py (the fusion rules)
// Upstream-Copyright: Copyright (C) 2014-2025 Intel Corporation, Valve Corporation, Collabora Ltd.
// Upstream-Copyright: Copyright (C) 2019 Valve Corporation (nir_opt_move.c)
// Upstream-Copyright: Copyright (C) 2019 Alyssa Rosenzweig (nir_lower_viewport_transform.c)
// Upstream-License: MIT
// The upstream part stays under its licence (LICENSES/MIT.txt); our changes
// are Apache-2.0. NOTICE lists this file from the Upstream lines above.
//! [`Nir`]: `nir_opt_peephole_select`, the inverted guards and the selects
//! it folds.

use super::*;

impl<'s> Nir<'s> {
    /// `block_check_for_allowed_instrs` (nir_opt_peephole_select.c:60-325)
    /// with a non-zero limit (so ALU is allowed), expensive ALU allowed,
    /// discards not, over the nodes of block `b`: None when an
    /// instruction may not run speculatively, else the count of the ALU
    /// operations that are neither move-like (`fneg`, `fabs`, `vec2`) nor
    /// `fsat` nor an `fmul` only an `fadd` reads (:247-306). A texture
    /// look-up refuses the block (:319). A uniform read is allowed in the
    /// GL front end's call (`uniforms`: a `load_deref` of a uniform with no
    /// indirect, :110-124) and refused in bifrost's (a `load_ubo` by then,
    /// whose `nir_instr_can_speculate` is false without
    /// `ACCESS_CAN_SPECULATE`, :140); there a uniform lane the block alone
    /// reads is such a load, where a lane a dominating block reads too was
    /// one load there (`nir_opt_cse`). A varying is never a load in a side:
    /// Mesa's GL path loads every fragment input at the shader's start, so
    /// a side reads a value. Measured: fvgtest_cover's scissor `if` (29
    /// operations, `frag[0..2]` and `frag[8]` read in its sides alone)
    /// keeps its branches (tools/mali/testdata/fvgtest_cover.expect.json);
    /// an `if` of twelve operations over varyings first read in its sides
    /// is a `CSEL` (pan_shc-out/s5_peep_big.json), and so is one of one
    /// operation over uniforms read in its side (s5_peep_small's sibling
    /// in pan_shc-out, the first `if` of s5_if_nested).
    pub(super) fn allowed(&self, b: u8, uniforms: bool, groups: Option<(&[u16], &[u8])>) -> Option<u32> {
        let mut count = 0u32;
        /* [`Nir::peephole_select`]'s `groups`: the counted operations'
         * (group, pass, operation) keys seen so far in the block, each
         * with its lanes counted */
        let mut seen = [((u16::MAX, 0u8, Kind::Phi), 0u8); 64];
        let mut nseen = 0usize;
        for k in 0..self.len {
            let id = self.order[k];
            if self.block[id as usize] != b {
                continue;
            }
            let nd = self.nodes[id as usize];
            match nd.kind {
                Kind::Alu(op) => {
                    for s in nd.src.iter().take(op.arity()) {
                        /* a word of an fp16 uniform's two lanes (the vertex
                         * walk's `vs_pair16`; [`super::super::nir::VsLadder`]):
                         * the load it is, as a lane's */
                        if let Val::Pair(u, _) = *s {
                            if !uniforms
                                && matches!(self.nodes[u as usize].kind, Kind::Uniform { .. })
                                && !self.load_read_above(u, b)
                            {
                                return None;
                            }
                            continue;
                        }
                        let Val::Lane(u, c) = *s else { continue };
                        let (ub, uk) = (self.block[u as usize], self.nodes[u as usize].kind);
                        if uk == Kind::Tex && ub == b {
                            return None;
                        }
                        if !uniforms
                            && matches!(uk, Kind::Uniform { .. })
                            && !self.lane_read_above(u, c, b)
                            && !self.load_read_above(u, b)
                        {
                            return None;
                        }
                    }
                    let free = match op {
                        Alu::Fneg | Alu::Fabs | Alu::Vec2 | Alu::Fclamp(super::super::bir::clamp::ZERO_ONE) => true,
                        Alu::Fmul => self.only_used_by_fadd_or_ffma(id),
                        _ => false,
                    };
                    /* a vector operation counts once a pair of fp16 lanes
                     * (`groups`): a pair is one vec2 instruction, whether
                     * one node of two lanes or two of one (the fragment
                     * walk's lanes; the vertex walk's `vec3` is a pair
                     * node and a lane node) */
                    let key = groups.and_then(|(o, p)| Some((*o.get(id as usize)?, *p.get(id as usize)?, nd.kind)));
                    let at = key.and_then(|k| seen[..nseen].iter().position(|s| s.0 == k));
                    let lanes = nd.width.max(1);
                    let paired = match (at, key) {
                        (Some(i), _) => {
                            let before = seen[i].1;
                            seen[i].1 += lanes;
                            seen[i].1.div_ceil(2) == before.div_ceil(2)
                        }
                        (None, Some(k)) if nseen < seen.len() => {
                            seen[nseen] = (k, lanes);
                            nseen += 1;
                            false
                        }
                        _ => false,
                    };
                    if !free && !paired {
                        count += 1;
                    }
                }
                /* `load_pixel_coord` is allowed and not counted (:170); an
                 * input's node stands where it was first read, its load at
                 * the start (the module text of `allowed`); a uniform's node
                 * is its lanes' FAU words, checked at their reads */
                Kind::PixelCoord | Kind::Input { .. } | Kind::Uniform { .. } => {}
                /* `load_front_face` and `load_instance_id` are allowed too
                 * (:166, :182); `load_vertex_id` is not in the list */
                Kind::Preload { reg } if reg != super::super::ra::VERTEX_ID => {}
                Kind::Preload { .. } => return None,
                Kind::Tex
                | Kind::TexDesc { .. }
                | Kind::UniformIdx { .. }
                | Kind::VsTex { .. }
                | Kind::VsTexLayer { .. }
                | Kind::FragCoordZw
                | Kind::Phi => return None,
                /* a `demote_if` (:227-232, `discard_ok` false in both calls
                 * that count ALU; the GL front end's third call,
                 * gl_nir_linker.c:107-111, is for a side of nothing but
                 * discards, which nir_fs.rs refuses by name) */
                Kind::Discard => return None,
                Kind::Sysval(_) | Kind::Lea { .. } | Kind::Addr { .. } | Kind::Store { .. } => return None,
            }
        }
        Some(count)
    }

    /// Lane `c` of load `u` is read by a node of a block that strictly
    /// dominates `b` (so NIR's load of it stood there).
    pub(super) fn lane_read_above(&self, u: u16, c: u8, b: u8) -> bool {
        (0..self.len).any(|k| {
            let id = self.order[k];
            let nb = self.block[id as usize];
            let nd = self.nodes[id as usize];
            let arity = match nd.kind {
                Kind::Alu(op) => op.arity(),
                Kind::Phi => 2,
                Kind::Store { .. } | Kind::Discard => 1,
                _ => 0,
            };
            nb != b && self.dominates(nb, b) && nd.src[..arity].contains(&Val::Lane(u, c))
        })
    }

    /// A lane of the fp16 uniform `u` is a lane of ([`Nir::uniform_load`])
    /// is read by a node of a block that strictly dominates `b`: NIR's one
    /// `load_ubo` of the uniform stands there (cflow_71_deadloop: `u_k.x`
    /// read before the loop, `u_k.y` in its passes alone, every guard a
    /// select).
    pub(super) fn load_read_above(&self, u: u16, b: u8) -> bool {
        let l = self.uniform_load[u as usize];
        l != u16::MAX
            && (0..self.len).any(|k| {
                let id = self.order[k];
                let nb = self.block[id as usize];
                let nd = self.nodes[id as usize];
                nb != b
                    && self.dominates(nb, b)
                    && nd.src[..nd.arity()]
                        .iter()
                        .any(|v| matches!(*v, Val::Lane(x, _) | Val::Pair(x, _) if self.uniform_load[x as usize] == l))
            })
    }

    /// `is_only_used_by_fadd` for the count: an `fadd` user, or the
    /// `ffma` the front end makes of a matrix product's `fadd(fmul)` (NIR
    /// holds that as the `fmul` and `fadd` the fusion joins later).
    pub(super) fn only_used_by_fadd_or_ffma(&self, id: u16) -> bool {
        self.uses(id).all(|(u, _)| match self.nodes[u as usize].kind {
            Kind::Alu(Alu::Fadd | Alu::Ffma) => true,
            Kind::Alu(Alu::Fneg) => self.only_used_by_fadd_or_ffma(u),
            _ => false,
        })
    }

    /// `nir_opt_peephole_select` (nir_opt_peephole_select.c:504-601), to
    /// a fixed point as each optimisation loop runs it: an `if` whose sides
    /// are one block each (:536-538), whose instructions may all run
    /// speculatively ([`Nir::allowed`] with `uniforms`) and whose counted
    /// operations number at most `limit` (:543-549) loses its branches:
    /// the sides' nodes join the block before (where they already stand in
    /// the order, :561-573), each phi becomes `bcsel(cond, then, else)`
    /// (:575-597) and the join block merges too. Mesa runs it twice on the
    /// way to BIR: the GL front end's loop with [`PEEPHOLE_LIMIT_GL`] and
    /// uniform reads allowed, then bifrost's with [`PEEPHOLE_LIMIT`] and
    /// the uniforms' `load_ubo`s refused (docs/notes/mali-lowering-map.md,
    /// gap 6). `nir_opt_collapse_if` (:409-502, nested `if`s with empty
    /// else sides) is not transcribed: no femtovg program nests an `if`.
    /// `inots` are the guards the front end's `nir_opt_if` inverted before
    /// its call ([`Nir::inverted_guards`]): each one's `inot` stands in the
    /// block before it, one more counted operation of the side that holds
    /// it (:286-306, an `inot` is no move).
    pub fn peephole_select(
        &mut self,
        limit: u32,
        uniforms: bool,
        inots: &[bool; MAX_IFS],
        groups: Option<(&[u16], &[u8])>,
    ) {
        let mut progress = true;
        while progress {
            progress = false;
            for i in 0..self.nifs {
                let r = self.ifs[i];
                if !r.live || r.then_first != r.then_last || r.else_first != r.else_last || r.brk.is_some() {
                    continue;
                }
                let (Some(a), Some(b)) =
                    (self.allowed(r.then_first, uniforms, groups), self.allowed(r.else_first, uniforms, groups))
                else {
                    continue;
                };
                let held = (0..self.nifs)
                    .filter(|&j| inots[j] && [r.then_first, r.else_first].contains(&self.ifs[j].before))
                    .count() as u32;
                if a + b + held > limit {
                    continue;
                }
                /* an `if` on `inot` of a compare ([`IfRegion::inot`]):
                 * `bcsel(inot(c), then, else)` is `bcsel(c, else, then)`,
                 * the compare the one the `inot` was of */
                if r.inot {
                    let Val::Lane(c, _) = r.cond else { continue };
                    let flipped = match self.nodes[c as usize].kind {
                        Kind::Alu(Alu::Icmp(Cmpf::Ne)) => Kind::Alu(Alu::Icmp(Cmpf::Eq)),
                        Kind::Alu(Alu::Icmp(Cmpf::Eq)) => Kind::Alu(Alu::Icmp(Cmpf::Ne)),
                        _ => continue,
                    };
                    self.nodes[c as usize].kind = flipped;
                }
                for k in 0..self.len {
                    let id = self.order[k] as usize;
                    if self.block[id] == r.after && self.nodes[id].kind == Kind::Phi {
                        let nd = self.nodes[id];
                        let (t, e) = if r.inot { (nd.src[1], nd.src[0]) } else { (nd.src[0], nd.src[1]) };
                        self.nodes[id] = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [r.cond, t, e], ..nd };
                    }
                }
                self.ifs[i].live = false;
                for b in [r.then_first, r.else_first, r.after] {
                    self.merge_block(b, r.before);
                }
                progress = true;
            }
        }
    }

    /// Side `first` of region `r` (one of its first blocks) holds a node.
    pub(super) fn side_holds(&self, r: &IfRegion, first: u8) -> bool {
        (0..self.len).any(|k| {
            let mut x = self.block[self.order[k] as usize];
            loop {
                if x == first {
                    return true;
                }
                if x == 0 || x == r.before {
                    return false;
                }
                x = self.dom[x as usize];
            }
        })
    }

    /// The guards ([`IfRegion::guard`]) `opt_if_simplification`
    /// (nir_opt_if.c:741-782) inverts: an `if` whose then side is empty and
    /// whose else side is not gets `inot` of its condition and its sides
    /// swapped. The GL front end's loop runs `nir_opt_if` before its
    /// `nir_opt_peephole_select` (gl_nir_linker.c:90-99), so a guard that
    /// call flattens becomes `bcsel(inot(c), rest, at_break)`, which
    /// `nir_opt_algebraic` turns back into `bcsel(c, at_break, rest)`
    /// (nir_opt_algebraic.py:971); one it leaves is `if (flt ..)` after
    /// `inot(fge(a, b))` is `flt(a, b)` (:739), and bifrost's call flattens
    /// it as `bcsel(flt, rest, at_break)` ([`Nir::invert_guards`]). Measured
    /// on case87_databreak.expect.json: of the eight guards the two
    /// innermost keep `fge` (their sides count 1 and 5 with the inner
    /// guard's `inot`, within [`PEEPHOLE_LIMIT_GL`]) and the six outer ones
    /// are `flt` (the next counts 9). Only the guards are inverted here: an
    /// `if` of the source with an empty then side has no reference.
    pub fn inverted_guards(&self) -> [bool; MAX_IFS] {
        let mut inv = [false; MAX_IFS];
        for (i, r) in self.ifs[..self.nifs].iter().enumerate() {
            inv[i] = r.live && r.guard && !self.side_holds(r, r.then_first) && self.side_holds(r, r.else_first);
        }
        inv
    }

    /// The inverted guards ([`Nir::inverted_guards`]) the front end's
    /// `nir_opt_peephole_select` left: the condition is the inverse
    /// comparison (`inot(fge(a, b))` is `flt(a, b)` and `inot(flt(a, b))`
    /// `fge(a, b)`, nir_opt_algebraic.py:738-739, the compare used once),
    /// the sides swapped and each phi's sources with them
    /// (`rewrite_phi_predecessor_blocks`, nir_opt_if.c:767-768). A compare
    /// read by anything else keeps its `inot`, a form no reference draws.
    pub fn invert_guards(&mut self, inv: &[bool; MAX_IFS]) -> Result<(), MaliError> {
        for i in 0..self.nifs {
            let r = self.ifs[i];
            if !inv[i] || !r.live {
                continue;
            }
            let Val::Lane(c, _) = r.cond else { return Err({ std::eprintln!("CFTRACE LoopForm {}:{}", file!(), line!()); MaliError::LoopForm }) };
            if self.uses(c).next().is_some() {
                return Err({ std::eprintln!("CFTRACE LoopForm {}:{}", file!(), line!()); MaliError::LoopForm });
            }
            let flip = |k: Cmpf| match k {
                Cmpf::Ge => Some(Cmpf::Lt),
                Cmpf::Lt => Some(Cmpf::Ge),
                _ => None,
            };
            self.nodes[c as usize].kind = match self.nodes[c as usize].kind {
                Kind::Alu(Alu::Fcmp(k)) => Kind::Alu(Alu::Fcmp(flip(k).ok_or(MaliError::LoopForm)?)),
                Kind::Alu(Alu::Icmp(k)) => Kind::Alu(Alu::Icmp(flip(k).ok_or(MaliError::LoopForm)?)),
                _ => return Err({ std::eprintln!("CFTRACE LoopForm {}:{}", file!(), line!()); MaliError::LoopForm }),
            };
            for k in 0..self.len {
                let id = self.order[k] as usize;
                if self.block[id] == r.after && self.nodes[id].kind == Kind::Phi {
                    self.nodes[id].src.swap(0, 1);
                }
            }
            let g = &mut self.ifs[i];
            (g.then_first, g.else_first) = (g.else_first, g.then_first);
            (g.then_last, g.else_last) = (g.else_last, g.then_last);
        }
        Ok(())
    }

    /// The guards of a loop whose test and `break` are one terminator
    /// ([`IfRegion::single`]): `complex_unroll_single_terminator`
    /// (nir_opt_loop_unroll.c:466-527) clones the values the loop leaves
    /// into both sides of its last pass's `if` (the "lcssa vars"), so that
    /// `if`'s then side is not empty and `opt_if_simplification`
    /// (nir_opt_if.c:741-782) leaves it, while every earlier pass's guard,
    /// its then side the empty `break`, is inverted and reaches the
    /// selects as `flt` ([`Nir::invert_guards`]). The front end's count
    /// ([`Nir::inverted_guards`]) does not apply to them: `inots` is
    /// cleared for each. Measured: cflow_71_deadloop.expect.json, whose
    /// ladder has `FCMP_OR.v2f16.ge` for the last pass and `.lt` for the
    /// seven before it (docs/notes/mali-control-flow.md).
    ///
    /// `partial`: the guards are those of a mediump loop unrolled by the
    /// local array it reads (nir_fs.rs `read_trips`). `partial_unroll`
    /// clones no lcssa values into the last pass's `if`, so every guard,
    /// the pass past the array's included, reaches the selects as `ilt`
    /// (deqp_loops2_fs_idx_tmp_float_dldl's five `ICMP_OR.s32.lt`).
    pub fn invert_ladder(&mut self, inots: &mut [bool; MAX_IFS], partial: bool) -> Result<(), MaliError> {
        let mut inv = [false; MAX_IFS];
        for i in 0..self.nifs {
            let r = self.ifs[i];
            if !r.live || !r.single {
                continue;
            }
            inots[i] = false;
            inv[i] = partial || self.ifs[..self.nifs].iter().any(|x| x.live && x.single && self.inside(&r, x.before));
        }
        self.invert_guards(&inv)
    }

    /// An inverted guard that stays a branch ([`Nir::invert_guards`]; femtovg's
    /// filter_image, whose 24 passes are too large for the peephole) is laid
    /// out as `emit_if` lays out the `if` `opt_if_simplification` made: the
    /// then side (the rest of the pass and the later ones) before the else
    /// side (the `break`'s block), so the blocks of the two sides are
    /// renumbered (fvg_filter_image.expect.json: each guard's `BRANCHZ.eq`
    /// skips the pass, the break's copies stand after it).
    pub fn lay_out_inverted_guards(&mut self) {
        loop {
            let r = self.live_ifs().find(|r| r.guard && r.else_first < r.then_first && r.else_last + 1 == r.then_first);
            let Some(r) = r.copied() else { return };
            let (lo, mid, hi) = (r.else_first, r.then_first, r.then_last);
            let map = |b: u8| match b {
                b if b >= lo && b < mid => b + (hi - mid + 1),
                b if b >= mid && b <= hi => b - (mid - lo),
                b => b,
            };
            for k in 0..self.n {
                self.block[k] = map(self.block[k]);
            }
            let old = self.dom;
            for b in 0..self.nblocks {
                self.dom[map(b) as usize] = map(old[b as usize]);
            }
            for r in self.ifs[..self.nifs].iter_mut() {
                for b in [
                    &mut r.before,
                    &mut r.then_first,
                    &mut r.then_last,
                    &mut r.else_first,
                    &mut r.else_last,
                    &mut r.after,
                ] {
                    *b = map(*b);
                }
            }
            for r in self.loops[..self.nloops].iter_mut() {
                for b in [&mut r.pre, &mut r.header, &mut r.latch, &mut r.exit] {
                    *b = map(*b);
                }
            }
        }
    }

    /// `nir_opt_constant_folding` of an operation whose sources are
    /// constants and `bcsel`s of two constants on one condition
    /// (nir_opt_constant_folding.c:59-140, `is_bcsel_with_two_constants`):
    /// the operation folds on each side and becomes a `bcsel` of the two
    /// results, where it stood. An fneg, a move and a conversion of the
    /// bit size are left (`should_fold_bcsel`); a 16-bit node too (no
    /// reference). Measured: case 87's count after the pass that may
    /// `continue`, `bcsel(c, 2.0, 3.0)`, plus 1.0 in each later pass, is
    /// `bcsel(c, 3.0, 4.0)` and so on (case87_databreak.expect.json, `%7`
    /// to `%17` of docs/notes/mali-loop-break.md).
    pub fn fold_const_selects(&mut self) {
        for k in 0..self.len {
            let id = self.order[k] as usize;
            let nd = self.nodes[id];
            let Kind::Alu(op) = nd.kind else { continue };
            if nd.bits != 32 || nd.width != 1 || matches!(op, Alu::Fneg | Alu::Vec2 | Alu::Bcsel) {
                continue;
            }
            let mut cond = None;
            let mut sides = [[Val::Undef; 3]; 2];
            let mut ok = true;
            for (s, v) in nd.src.iter().enumerate().take(op.arity()) {
                match *v {
                    Val::Const(_) => {
                        sides[0][s] = *v;
                        sides[1][s] = *v;
                    }
                    Val::Lane(n, 0) => match self.nodes[n as usize] {
                        NirNode {
                            kind: Kind::Alu(Alu::Bcsel),
                            src: [c, a @ Val::Const(_), b @ Val::Const(_)],
                            bits: 32,
                            width: 1,
                        } if cond.is_none_or(|x| x == c) => {
                            cond = Some(c);
                            sides[0][s] = a;
                            sides[1][s] = b;
                        }
                        _ => ok = false,
                    },
                    _ => ok = false,
                }
            }
            let Some(c) = cond.filter(|_| ok) else { continue };
            let fold = |nir: &mut Self, s: [Val; 3]| match nir.alu(op, s[0], s[1], s[2]) {
                Ok(v @ Val::Const(_)) => Some(v),
                _ => None,
            };
            let (Some(a), Some(b)) = (fold(self, sides[0]), fold(self, sides[1])) else { continue };
            self.nodes[id] = NirNode { kind: Kind::Alu(Alu::Bcsel), src: [c, a, b], bits: 32, width: 1 };
        }
    }

    /// `nir_opt_cse` of the comparisons the flattening left equal in one
    /// block: the walk made each in its own side (neither dominating the
    /// other, so its eager CSE kept both, [`Nir::alu`]), and once the
    /// sides merged Mesa's next optimisation round keeps the first. Its
    /// readers read the first; the other dies (the next [`dce`]).
    /// Measured: case 87's `top > 0.5`, the `continue`'s test inside the
    /// loop and the colour's after it, one `FCMP_OR` in
    /// case87_databreak.expect.json.
    pub fn cse_compares(&mut self) {
        for k in 0..self.len {
            let id = self.order[k];
            let nd = self.nodes[id as usize];
            if !matches!(nd.kind, Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_))) {
                continue;
            }
            let first = (0..k).map(|j| self.order[j]).find(|&j| {
                let e = self.nodes[j as usize];
                e.kind == nd.kind
                    && e.bits == nd.bits
                    && e.src == nd.src
                    && self.dominates(self.block[j as usize], self.block[id as usize])
            });
            let Some(first) = first else { continue };
            for j in 0..self.len {
                let u = self.order[j] as usize;
                for s in self.nodes[u].src.iter_mut() {
                    if let Val::Lane(n, c) = *s {
                        if n == id {
                            *s = Val::Lane(first, c);
                        }
                    }
                }
            }
            for r in self.ifs[..self.nifs].iter_mut() {
                if let Val::Lane(n, c) = r.cond {
                    if n == id {
                        r.cond = Val::Lane(first, c);
                    }
                }
            }
        }
    }
}
