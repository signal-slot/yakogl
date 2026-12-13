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
//! [`Nir`]: what nodes read, the samplers and inputs a shader uses, and a
//! node's users.

use super::*;

impl<'s> Nir<'s> {
    pub(super) fn note(&mut self, p: Prod) {
        self.prods |= 1 << p as u32;
    }

    /// A production of the shader's own code (the viewport transform's
    /// arithmetic is every program's and names none).
    pub(super) fn note_user(&mut self, p: Prod) {
        if self.user {
            self.note(p);
        }
    }

    /// Node `n` reads an attribute or the vertex or instance ID, itself or
    /// through its sources (`nir_vertex_divergence_analysis`: the value is
    /// divergent).
    pub(super) fn reads_attribute(&self, n: u16) -> bool {
        self.reads(n, |k| matches!(k, Kind::Input { .. } | Kind::Preload { .. }))
    }

    /// Node `n` reads a texture look-up, itself or through its sources: a
    /// value Mesa's link neither propagates into the fragment shader (a
    /// `tex` is no uniform expression, nir_opt_varyings.c:2846-2878) nor
    /// rewrites.
    pub(super) fn reads_tex(&self, n: u16) -> bool {
        self.reads(n, |k| matches!(k, Kind::VsTex { .. }))
    }

    /// Node `n` reads a uniform array's element at a run-time index, itself
    /// or through its sources ([`Kind::UniformIdx`]).
    pub(super) fn reads_indexed(&self, n: u16) -> bool {
        self.reads(n, |k| matches!(k, Kind::UniformIdx { .. }))
    }

    /// Node `n` is arithmetic on uniforms and constants alone: no
    /// attribute, look-up, run-time index or phi behind it (a lane Mesa's
    /// link promotes to flat, [`super::super::link::VaryingConsts::push_flat`]).
    pub(super) fn uniform_only(&self, n: u16) -> bool {
        !self.reads(n, |k| !matches!(k, Kind::Uniform { .. } | Kind::Alu(_)))
    }

    /// Node `n` is convergent (`nir_vertex_divergence_analysis`): no
    /// attribute, vertex or instance ID or phi behind it. A run-time
    /// indexed read at an int uniform and a look-up at such values are,
    /// so Mesa's link promotes their lanes to flat as it does those of
    /// uniforms alone (nir_opt_varyings.c:4964-5002; measured:
    /// uniarray_vs.expect.json and unitype_116v.expect.json load
    /// `.src_flat32`).
    pub(super) fn convergent(&self, n: u16) -> bool {
        /* a [`VsLadder`]'s join is as convergent as its sources: its `if`
         * tests a compare of a uniform */
        !self.reads_node(n, |x, k| {
            matches!(k, Kind::Input { .. } | Kind::Preload { .. }) || (k == Kind::Phi && !ladder_join(self, x))
        })
    }

    /// Node `n` is, or reads through its sources, a node of a kind `f`
    /// accepts.
    pub(super) fn reads(&self, n: u16, f: impl Fn(Kind) -> bool) -> bool {
        self.reads_node(n, |_, k| f(k))
    }

    /// Node `n` is, or reads through its sources, a node `f` accepts by its
    /// index and kind.
    pub(super) fn reads_node(&self, n: u16, f: impl Fn(u16, Kind) -> bool) -> bool {
        let mut seen = [0u64; MAX_NODES.div_ceil(64)];
        let mut stack = [0u16; MAX_NODES];
        let mut sp = 1;
        stack[0] = n;
        while sp > 0 {
            sp -= 1;
            let x = stack[sp] as usize;
            if seen[x / 64] & (1 << (x % 64)) != 0 {
                continue;
            }
            seen[x / 64] |= 1 << (x % 64);
            let nd = self.nodes[x];
            if f(x as u16, nd.kind) {
                return true;
            }
            for v in nd.src {
                /* each node is pushed at most once a source, at most three
                 * a node: the unvisited fit */
                if let Val::Lane(y, _) | Val::Pair(y, _) = v {
                    if seen[y as usize / 64] & (1 << (y % 64)) == 0 && sp < stack.len() {
                        stack[sp] = y;
                        sp += 1;
                    }
                }
            }
        }
        false
    }

    pub fn has(&self, p: Prod) -> bool {
        self.prods & (1 << p as u32) != 0
    }

    /// A vertex shader's live look-ups ([`Kind::VsTex`]) as (descriptor
    /// index, sampler binding), in program order: the bindings the stage
    /// reads at indices 0, 1, .. of its tables (one pair per look-up; a
    /// sampler read twice repeats).
    pub fn bound_samplers(&self) -> impl Iterator<Item = (u8, u8)> + '_ {
        self.order[..self.len].iter().filter_map(|&id| match self.nodes[id as usize].kind {
            Kind::VsTex { sampler, index, .. } => Some((index, sampler)),
            _ => None,
        })
    }

    /// The descriptor indices of the live cube look-ups ([`Kind::VsTex`]
    /// with `cube`), in program order ([`super::super::MaliShader::cube_samplers`]).
    pub fn cube_samplers(&self) -> impl Iterator<Item = u8> + '_ {
        self.order[..self.len].iter().filter_map(|&id| match self.nodes[id as usize].kind {
            Kind::VsTex { cube: true, index, .. } => Some(index),
            _ => None,
        })
    }

    /// The descriptor indices of the live cube look-ups read as six-layer
    /// 2D arrays ([`Kind::VsTex`] with `layers`, the `cube_noseam`
    /// read), in program order ([`super::super::MaliShader::cube_layers`]).
    pub fn cube_layers(&self) -> impl Iterator<Item = u8> + '_ {
        self.order[..self.len].iter().filter_map(|&id| match self.nodes[id as usize].kind {
            Kind::VsTex { cube: true, layers: true, index, .. } => Some(index),
            _ => None,
        })
    }

    /// The attribute record of location `loc`, which is its `LD_ATTR`
    /// index: how many of the locations Mesa numbers ([`Nir::counted`])
    /// are below `loc` (docs/notes/mali-builtin-inputs.md, "Attribute
    /// records").
    pub fn attribute_record(&self, loc: u8) -> Result<u8, MaliError> {
        let below = 1u64.checked_shl(u32::from(loc)).ok_or(MaliError::Defect(Defect::IrIndex))? - 1;
        Ok((self.counted & below).count_ones() as u8)
    }

    /// The attribute locations a load in the order reads, one bit each.
    pub(in super::super) fn inputs_read(&self) -> Result<u64, MaliError> {
        let mut read = 0u64;
        for &id in &self.order[..self.len] {
            if let Kind::Input { loc, .. } = self.nodes[id as usize].kind {
                read |= 1u64.checked_shl(u32::from(loc)).ok_or(MaliError::Defect(Defect::IrIndex))?;
            }
        }
        Ok(read)
    }

    /// The attribute locations the values `roots` read, themselves or
    /// through their sources, one bit each.
    pub(super) fn inputs_of(&self, roots: &[Val]) -> Result<u64, MaliError> {
        let mut seen = [0u64; MAX_NODES.div_ceil(64)];
        let mut stack = [0u16; MAX_NODES];
        let mut sp = 0;
        let mut read = 0u64;
        /* a node is marked when pushed, so each is pushed once: the stack
         * holds them all */
        let push = |v: Val, seen: &mut [u64], stack: &mut [u16], sp: &mut usize| {
            if let Val::Lane(y, _) | Val::Pair(y, _) = v {
                let y = y as usize;
                if seen[y / 64] & (1 << (y % 64)) == 0 {
                    seen[y / 64] |= 1 << (y % 64);
                    *stack.get_mut(*sp).ok_or(MaliError::Defect(Defect::IrIndex))? = y as u16;
                    *sp += 1;
                }
            }
            Ok::<(), MaliError>(())
        };
        for &v in roots {
            push(v, &mut seen, &mut stack, &mut sp)?;
        }
        while sp > 0 {
            sp -= 1;
            let nd = self.nodes[stack[sp] as usize];
            if let Kind::Input { loc, .. } = nd.kind {
                read |= 1u64.checked_shl(u32::from(loc)).ok_or(MaliError::Defect(Defect::IrIndex))?;
            }
            for v in nd.src {
                push(v, &mut seen, &mut stack, &mut sp)?;
            }
        }
        Ok(read)
    }
}

impl<'s> Nir<'s> {
    pub(in super::super) fn uses(&self, id: u16) -> impl Iterator<Item = (u16, usize)> + '_ {
        (0..self.len).flat_map(move |k| {
            let u = self.order[k];
            let nd = self.nodes[u as usize];
            let arity = nd.arity();
            (0..arity)
                .filter(move |&s| matches!(nd.src[s], Val::Lane(n, _) | Val::Pair(n, _) if n == id))
                .map(move |s| (u, s))
        })
    }
}

impl NirNode {
    /// The sources the node reads (`nir_foreach_src`): an operation's
    /// arity, a phi's two, a store's or discard's one, a look-up's staging
    /// words. The `f2f16` of two 32-bit lanes (`V2F32_TO_V2F16`,
    /// nir_fs.rs `vectorise_int_sources`) reads both.
    pub fn arity(&self) -> usize {
        match self.kind {
            Kind::Alu(Alu::F2f16) if self.width == 2 => 2,
            Kind::Alu(a) => a.arity(),
            Kind::Store { .. } | Kind::UniformIdx { .. } | Kind::Discard => 1,
            /* a fragment look-up's computed coordinate (nir_fs.rs
             * `TexCoord::Computed`; undefined for the other forms) */
            Kind::Phi | Kind::VsTex { explicit: false, layers: false, .. } => 2,
            /* a cube's third staging source (nir_fs.rs); a layered vertex
             * look-up's layer and level node */
            Kind::Tex | Kind::VsTex { .. } => 3,
            Kind::VsTexLayer { explicit } => 1 + usize::from(explicit),
            _ => 0,
        }
    }
}
