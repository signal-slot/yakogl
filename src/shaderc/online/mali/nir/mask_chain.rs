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
//! Products of compare results ([`MaskChain`]).

use super::*;

/// A factor's condition in a product of dEQP's compare results that
/// separate statements build (`v = 1.0; v *= compare_a(..); v *=
/// compare_b(..)`, uniform_api's vertex shaders), as [`vs_mask_tree`] joins
/// them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mask {
    /// `flt(fabs(x), c)` at 16 bits ([`vs_cmp_side`]): the fp16 value, true
    /// while its `fabs` is still to make, `c` as a half.
    Cmp16(Val, bool, u16),
    /// `ieq(x, 0)` of a 32-bit word ([`vs_zero_test`]).
    Zero(Val),
    /// `inot(a)` of a 32-bit boolean, the `inot` still to make.
    Neg(Val),
    /// A 32-bit boolean.
    Pos(Val),
}

/// The most factors of one product [`MaskChain`] holds: Mesa has no bound
/// (a statement chain is one `fmul` a statement), and dEQP's uniform_api
/// vertex shaders reach 144 (`uniform_api.random.3`, `.random.79` 69).
pub(super) const MAX_MASK_CHAIN: usize = 3 * 64;

/// A bit per factor of a [`MaskChain`] ([`MAX_MASK_CHAIN`] of them).
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) struct Bits([u64; MAX_MASK_CHAIN / 64]);

impl Bits {
    pub(super) const NONE: Bits = Bits([0; MAX_MASK_CHAIN / 64]);

    pub(super) fn get(&self, k: usize) -> bool {
        k < MAX_MASK_CHAIN && self.0[k / 64] & (1 << (k % 64)) != 0
    }

    pub(super) fn set(&mut self, k: usize, b: bool) {
        if b {
            self.0[k / 64] |= 1 << (k % 64);
        }
    }

    /// Bits 0..n are all set.
    pub(super) fn all(&self, n: usize) -> bool {
        (0..n).all(|k| self.get(k))
    }

    pub(super) fn any(&self) -> bool {
        self.0.iter().any(|&w| w != 0)
    }
}

/// The products the walk holds at once ([`vs_chain_step`]): a statement
/// chain, `compare_mat4`'s product and the `compare_vec4` product under
/// it, and what a struct's compares nest beside them.
pub(super) const MAX_MASK_CHAINS: usize = 8;

/// A product of compare results the walk is in ([`vs_chain_step`]): what
/// names it (the local a statement chain `v *= ..` carries it in, or the IR
/// value of an expression product's last `fmul`), the value it has so far
/// and each factor's condition in order.
#[derive(Clone, Copy)]
pub(super) struct MaskChain {
    pub(super) live: bool,
    pub(super) stmt: bool,
    pub(super) key: u32,
    pub(super) block: u8,
    pub(super) root: Val,
    pub(super) n: usize,
    pub(super) leaf: [Mask; MAX_MASK_CHAIN],
    /// Bit k: factor k is a compare's own select (`a == b ? 1.0 : 0.0`),
    /// a `b2f` when Mesa's first nir_opt_algebraic run visits the product.
    pub(super) simple: Bits,
    /// Bit k: factor k is itself a product (another chain's value), which
    /// is a `b2f` only some runs later.
    pub(super) nested: Bits,
    /// A factor [`vs_mask_tree`]'s models do not hold: a scalar `bool ==
    /// false`, or a factor of neither kind.
    pub(super) odd: bool,
    /// A factor is odd for another reason than a uniform word's `==
    /// false` (which [`vs_model_tree`] takes).
    pub(super) odd_other: bool,
    /// A factor is a vector's `==`.
    pub(super) vector: bool,
    /// Bit k: factor k is a vector's `==`.
    pub(super) vecs: Bits,
    /// How many nodes [`vs_model_mixed`] made for the chain's last value
    /// ([`Nir::chain_emit`] holds them, by the chain's place).
    pub(super) nemit: usize,
    /// `root` is not [`vs_mask_tree`]'s (the pairwise arms made it).
    pub(super) pairwise: bool,
    /// The nodes that made `root` the float of its condition
    /// ([`vs_mask_value`]), and of an expression's product the nodes of its
    /// joins too: Mesa has them once, after the last factor (a function's
    /// calls all stand before the product of their results), so the next
    /// reader of the chain takes them out of the order again.
    pub(super) prov: [u16; MAX_CHAIN_NODES],
    pub(super) nprov: usize,
    /// How many of `prov`, from its end, are the value's own nodes: all
    /// that goes when the chain is read as one factor of another product
    /// (its joins are that factor's condition).
    pub(super) nvalue: usize,
    /// Per factor of a statement chain, the node that stood last when its
    /// statement was reached.
    pub(super) anchor: [u16; MAX_MASK_CHAIN],
}

/// The nodes [`vs_model_mixed`] makes for one chain: the joins, compares
/// and `inot`s of [`MAX_MASK_CHAIN`] factors, a `compare_mat4` (sixteen
/// fp16 compares, fifteen `fmax`) among them.
pub(super) const MAX_BOOL_NODES: usize = 1024;

/// The nodes [`MaskChain::prov`] holds: the three of a value and the joins
/// of four factors (two `fabs` and an `fmax` each).
pub(super) const MAX_CHAIN_NODES: usize = 16;

impl MaskChain {
    pub(super) const NONE: MaskChain = MaskChain {
        live: false,
        stmt: false,
        key: 0,
        block: 0,
        root: Val::Undef,
        n: 0,
        leaf: [Mask::Pos(Val::Undef); MAX_MASK_CHAIN],
        simple: Bits::NONE,
        nested: Bits::NONE,
        odd: false,
        odd_other: false,
        vector: false,
        vecs: Bits::NONE,
        nemit: 0,
        pairwise: false,
        prov: [0; MAX_CHAIN_NODES],
        nprov: 0,
        nvalue: 0,
        anchor: [u16::MAX; MAX_MASK_CHAIN],
    };

    pub(super) fn push(&mut self, vs: &Nir<'_>, k: Mask, f: Factor) -> Result<(), MaliError> {
        if self.n == MAX_MASK_CHAIN {
            return Err(MaliError::IntValue);
        }
        self.leaf[self.n] = k;
        self.anchor[self.n] = if vs.len == 0 { u16::MAX } else { vs.order[vs.len - 1] };
        self.simple.set(self.n, f.simple);
        self.nested.set(self.n, f.nested);
        self.odd |= f.odd;
        self.odd_other |= f.odd && !f.neg_word;
        self.vector |= f.vector;
        self.vecs.set(self.n, f.vector);
        self.n += 1;
        Ok(())
    }

    /// The chain is read as one factor: only its value's nodes are left
    /// to drop.
    pub(super) fn as_factor(&mut self) {
        let keep = self.nprov - self.nvalue;
        self.prov.copy_within(keep..self.nprov, 0);
        self.nprov = self.nvalue;
    }

    /// The nodes of `prov` no other node reads leave the order.
    pub(super) fn drop_prov(&mut self, vs: &mut Nir<'_>) {
        let prov = self.prov;
        let np = self.nprov;
        self.nprov = 0;
        self.nvalue = 0;
        if prov[..np].iter().any(|&id| vs.uses(id).any(|(u, _)| !prov[..np].contains(&u))) {
            return;
        }
        for &id in &prov[..np] {
            if let Some(at) = vs.order[..vs.len].iter().position(|&x| x == id) {
                vs.order.copy_within(at + 1..vs.len, at);
                vs.len -= 1;
            }
        }
    }
}

/// What a factor of a product is to [`MaskChain`].
#[derive(Clone, Copy, Default)]
pub(super) struct Factor {
    pub(super) simple: bool,
    pub(super) nested: bool,
    pub(super) odd: bool,
    /// Odd for nothing but a uniform word's `== false` ([`Mask::Neg`]).
    pub(super) neg_word: bool,
    pub(super) vector: bool,
}

/// The condition of a lane `v` that is the float of a compare, or None:
/// [`vs_cmp_side`]'s, [`vs_zero_test`]'s or [`vs_b2f_mask`]'s, in the order
/// the product arms of the walk try them.
pub(super) fn vs_mask_of(vs: &Nir<'_>, m: &Module<'_>, v: Val) -> Option<Mask> {
    if let Some((x, leaf, c)) = vs_cmp_side(vs, v) {
        return Some(Mask::Cmp16(x, leaf, c));
    }
    if let Some(x) = vs_zero_test(vs, v) {
        return Some(Mask::Zero(x));
    }
    match vs_b2f_mask(vs, m, v)? {
        (true, a) => Some(Mask::Pos(a)),
        (false, a) => Some(Mask::Neg(a)),
    }
}

/// The 32-bit boolean of a condition: a 16-bit compare's mask widened
/// (`S16_TO_S32`, as `pan_nir_lower_bool_to_bitsize` converts it where a
/// 32-bit `iand` reads it), a zero test's `ieq`, a negation's `inot`.
pub(super) fn vs_mask32(vs: &mut Nir<'_>, k: Mask) -> Result<Val, MaliError> {
    let u = Val::Undef;
    match k {
        Mask::Cmp16(x, leaf, c) => {
            let x = if leaf { vs.alu_sized(Alu::Fabs, 16, x, u, u)? } else { x };
            let k = vs.alu_sized(Alu::Fcmp(Cmpf::Lt), 16, x, Val::Const(u32::from(c) * 0x1_0001), u)?;
            vs.alu(Alu::I2i32, k, u, u)
        }
        Mask::Zero(x) => vs.alu(Alu::Icmp(Cmpf::Eq), x, Val::Const(0), u),
        Mask::Neg(a) => vs.alu(Alu::Inot, a, u, u),
        Mask::Pos(a) => Ok(a),
    }
}
