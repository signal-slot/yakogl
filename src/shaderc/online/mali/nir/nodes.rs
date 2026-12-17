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
//! [`Nir`]: making nodes: loads, operations and the cube and LOD words.

use super::*;

/// A slot whose node left the table ([`Nir::leave`]): no node is an `fadd` of 0 bits.
const LEFT: NirNode = NirNode { kind: Kind::Alu(Alu::Fadd), src: [Val::Undef; 3], bits: 0, width: 1 };

impl<'s> Nir<'s> {
    pub(super) fn push(&mut self, kind: Kind, src: [Val; 3]) -> Result<u16, MaliError> {
        self.push_sized(kind, src, 32)
    }

    pub(super) fn push_sized(&mut self, kind: Kind, src: [Val; 3], bits: u8) -> Result<u16, MaliError> {
        self.push_node(NirNode { kind, src, bits, width: 1 })
    }

    /// Marks exact every node that the values `roots` read, through every
    /// source: glsl_to_nir makes an invariant output's assignment exact
    /// (with `propagate_invariance`, every temporary it reads), and
    /// `nir_opt_cse` keeps `exact` on the one instruction left of two equal
    /// ones (nir_instr_set.c: `exact` is or-ed in), so a term an invariant
    /// output shares with another output is exact in both
    /// (deqp_misc2_invariant_cse).
    pub(in super::super) fn mark_exact(&mut self, roots: &[Val]) {
        let node = |v: Val| match v {
            Val::Lane(n, _) | Val::Pair(n, _) => Some(n as usize),
            _ => None,
        };
        for &v in roots {
            if let Some(n) = node(v).filter(|&n| n < self.n) {
                self.exact[n] = true;
            }
        }
        /* a fixpoint: a node rewritten in place may read a later one */
        loop {
            let mut changed = false;
            for x in (0..self.n).rev() {
                if !self.exact[x] {
                    continue;
                }
                for s in self.nodes[x].src {
                    if let Some(n) = node(s).filter(|&n| n < self.n && !self.exact[n]) {
                        self.exact[n] = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// Node `nd`, appended to the program order.
    pub(in super::super) fn push_node(&mut self, nd: NirNode) -> Result<u16, MaliError> {
        let id = self.slot()?;
        self.nodes[id as usize] = nd;
        /* a node of an invariant output's exact arithmetic is exact, every
         * lane of it: `propagate_invariance` makes the variable precise,
         * not only the lanes the output reads (deqp_cfold3_inv_highp_loop2's
         * lane w, [`fuse`]) */
        self.exact[id as usize] = self.exact_build;
        self.block[id as usize] = self.cur;
        self.order[self.len] = id;
        self.len += 1;
        Ok(id)
    }

    /// The slot of a new node: the next one the table has never held, and
    /// once there is none, one a replaced tree left ([`Nir::leave`]), as
    /// new as a first slot (no flag of the node it held). So the table
    /// limits the nodes a shader holds at one time, as Mesa's instruction
    /// list does, not every node the walk ever made; a shader that fits
    /// without a second use of a slot numbers its nodes as before. A
    /// slot taken again after the shader's own code has an id below
    /// `user_end`: its node is not exact, and [`fuse`] names its
    /// production as the shader's own.
    pub(in super::super) fn slot(&mut self) -> Result<u16, MaliError> {
        if self.n < MAX_NODES {
            self.n += 1;
            return Ok(self.n as u16 - 1);
        }
        let id = (0..self.n).find(|&i| self.nodes[i] == LEFT).ok_or(MaliError::TooManyValues)?;
        self.exact[id] = false;
        self.nonuniform[id] = false;
        self.uniform_load[id] = u16::MAX;
        self.live[id] = false;
        for bits in [&mut self.member_f16, &mut self.member_mat, &mut self.medium32] {
            bits[id / 64] &= !(1 << (id % 64));
        }
        /* an expression product whose root stood here is the left tree's */
        for e in self.exprs.iter_mut().filter(|e| usize::from(e.root) == id) {
            *e = ExprProd::NONE;
        }
        Ok(id as u16)
    }

    /// Node `id` of a tree a statement replaced, which nothing reads any
    /// more, leaves the order and the table: its slot is free for a later
    /// node ([`Nir::slot`]). `uniform_api.random.21`'s vertex shader
    /// multiplies one varying by a compare 24 times, and each statement's
    /// model makes the whole product's tree again (model_mixed.rs
    /// `vs_model_mixed`): the trees it left were half of a full table.
    pub(super) fn leave(&mut self, id: u16) {
        if let Some(at) = self.order[..self.len].iter().position(|&x| x == id) {
            self.order.copy_within(at + 1..self.len, at);
            self.len -= 1;
            self.nodes[id as usize] = LEFT;
        }
    }

    /// The node of a load, CSE'd by what it loads; `comps` grows to the
    /// widest load of the same thing.
    pub(in super::super) fn load(&mut self, kind: Kind) -> Result<u16, MaliError> {
        for i in 0..self.n {
            let k = self.nodes[i].kind;
            let hit = match (k, kind) {
                (Kind::Input { loc: a, .. }, Kind::Input { loc: b, .. }) => a == b,
                (Kind::Uniform { dword: a, .. }, Kind::Uniform { dword: b, .. }) => a == b,
                (Kind::Sysval(a), Kind::Sysval(b)) => a == b,
                (Kind::Preload { reg: a }, Kind::Preload { reg: b }) => a == b,
                _ => false,
            };
            if hit {
                self.nodes[i].kind = match (k, kind) {
                    (Kind::Input { loc, comps: a }, Kind::Input { comps: b, .. }) => {
                        Kind::Input { loc, comps: a.max(b) }
                    }
                    (Kind::Uniform { dword, comps: a }, Kind::Uniform { comps: b, .. }) => {
                        Kind::Uniform { dword, comps: a.max(b) }
                    }
                    (k, _) => k,
                };
                return Ok(i as u16);
            }
        }
        self.push(kind, [Val::Undef; 3])
    }

    /// [`Nir::load`] of 16-bit lanes (a vertex shader's fp16 uniform,
    /// [`fp16_uniform`]).
    pub(in super::super) fn load16(&mut self, kind: Kind) -> Result<u16, MaliError> {
        let n = self.load(kind)?;
        self.nodes[n as usize].bits = 16;
        Ok(n)
    }

    /// One 32-bit scalar operation, folded, simplified and CSE'd as NIR
    /// would (a highp fragment shader's too, nir_fs.rs).
    pub(in super::super) fn alu(&mut self, op: Alu, a: Val, b: Val, c: Val) -> Result<Val, MaliError> {
        let bits = if op == Alu::F2f16 { 16 } else { 32 };
        self.alu_sized(op, bits, a, b, c)
    }

    /// `build_cube_desc` (pan_nir_lower_tex.c:103-128) over
    /// `build_cube_coord2_face` (:68-100) of the direction `(x, y, z)`, in
    /// the builder's order: the face transform's two lanes, the face's S and
    /// T, `0.5 / max{x, y, z}` as `lower_fdiv` leaves it (`fmul(0.5,
    /// frcp(max))`), `fsat(ffma(s, k, 0.5))` for each, the face packed above
    /// S's bit 29. `va_lower_tex` makes it in either stage (it does not look
    /// at the stage): the two staging words S and T.
    pub(in super::super) fn cube_desc(&mut self, x: Val, y: Val, z: Val) -> Result<(Val, Val), MaliError> {
        let (s, t, face) = self.cube_coord2_face(x, y, z)?;
        Ok((self.alu(Alu::BitfieldSelect, Val::Const(CUBE_S_MASK), s, face)?, t))
    }

    /// The `cube_noseam` form of [`Nir::cube_desc`]
    /// (docs/notes/mali-cube-noseam.md): the same face, S and T, and in
    /// place of the face bits above S the layer of the face in the cube's
    /// six-layer 2D array view, `u2f32(face >> 29)` (`CUBEFACE2_V9`'s face
    /// in bits 29-31; the layer of an array `TEX_SINGLE` is fp32, as
    /// `va_lower_tex` stages a `sampler2DArray` coordinate's third lane,
    /// pan_nir_lower_tex.c:835-849). The three words S, T and the layer.
    pub(in super::super) fn cube_layer(&mut self, x: Val, y: Val, z: Val) -> Result<(Val, Val, Val), MaliError> {
        let (s, t, face) = self.cube_coord2_face(x, y, z)?;
        let index = self.alu(Alu::Ushr, face, Val::Const(CUBE_FACE_SHIFT), Val::Undef)?;
        Ok((s, t, self.alu(Alu::U2f, index, Val::Undef, Val::Undef)?))
    }

    /// `build_cube_coord2_face` (pan_nir_lower_tex.c:68-100): the face's S
    /// and T in [0, 1] and the face word (the index in bits 29-31).
    pub(super) fn cube_coord2_face(&mut self, x: Val, y: Val, z: Val) -> Result<(Val, Val, Val), MaliError> {
        let max = self.alu(Alu::Cubeface1, x, y, z)?;
        let face = self.alu(Alu::Cubeface2, x, y, z)?;
        let s = self.alu(Alu::CubeSsel, z, x, face)?;
        let t = self.alu(Alu::CubeTsel, y, z, face)?;
        let r = self.alu(Alu::Frcp, max, Val::Undef, Val::Undef)?;
        let k = self.alu(Alu::Fmul, Val::Const(F32_HALF), r, Val::Undef)?;
        let s = self.alu(Alu::Ffma, s, k, Val::Const(F32_HALF))?;
        let s = self.alu(Alu::Fclamp(clamp::ZERO_ONE), s, Val::Undef, Val::Undef)?;
        let t = self.alu(Alu::Ffma, t, k, Val::Const(F32_HALF))?;
        let t = self.alu(Alu::Fclamp(clamp::ZERO_ONE), t, Val::Undef, Val::Undef)?;
        Ok((s, t, face))
    }

    /// An explicit level's staging word, `u2u32(build_sfixed_8_8(lod))`:
    /// f2i16(fsat_signed(lod * 1/16) * 4096) (pan_nir_lower_tex.c:136-141,
    /// :934-937).
    pub(in super::super) fn sfixed_8_8(&mut self, level: Val) -> Result<Val, MaliError> {
        let x = self.alu(Alu::Fmul, level, Val::Const(LOD_DIV16), Val::Undef)?;
        let x = self.alu(Alu::Fclamp(clamp::M1_1), x, Val::Undef, Val::Undef)?;
        let x = self.alu(Alu::Fmul, x, Val::Const(LOD_8_8), Val::Undef)?;
        let x = self.alu_sized(Alu::F2i, 16, x, Val::Undef, Val::Undef)?;
        self.alu(Alu::U2u32, x, Val::Undef, Val::Undef)
    }
}
