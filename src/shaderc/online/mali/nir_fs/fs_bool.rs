// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`Fs`]: compares, masks, selects and boolean chains.

use super::*;

impl<'s> Fs<'s> {
    /// `inot(c)` of a highp compare's mask `c`, folded into the inverse
    /// compare (nir_opt_algebraic.py: `inot(flt(a, b))` is `fge(a, b)`,
    /// `inot(ieq(a, b))` `ine(a, b)`), made where `c` was.
    pub(super) fn inverse_compare(&mut self, c: Val) -> Result<Val, MaliError> {
        let Val::Lane(n, 0) = c else { return Err(MaliError::IfForm) };
        let nd = self.nir.nodes[n as usize];
        let inv = |x: Cmpf| match x {
            Cmpf::Lt => Cmpf::Ge,
            Cmpf::Ge => Cmpf::Lt,
            Cmpf::Le => Cmpf::Gt,
            Cmpf::Gt => Cmpf::Le,
            Cmpf::Eq => Cmpf::Ne,
            Cmpf::Ne => Cmpf::Eq,
        };
        let op = match nd.kind {
            Kind::Alu(Alu::Fcmp(x)) if nd.bits == 32 => Alu::Fcmp(inv(x)),
            Kind::Alu(Alu::Icmp(x)) if nd.bits == 32 => Alu::Icmp(inv(x)),
            /* an fp16 compare's 16-bit mask (a mediump kept loop's fp16
             * float counter, deqp_loops_fs_float_uni: `FCMP_OR.v2f16.ge`) */
            Kind::Alu(Alu::Fcmp(x)) if nd.bits == 16 && nd.width == 1 => {
                let at = self.origin[n as usize] as usize;
                return self.node(Alu::Fcmp(inv(x)), nd.src, at);
            }
            _ => return Err(MaliError::IfForm),
        };
        let at = self.origin[n as usize] as usize;
        self.op32(op, nd.src, at)
    }

    /// `v` is a lane of an fp16 value of a highp shader: a mediump
    /// expression on gl_FragCoord ([`Fs::alu16`]), not a compare's mask.
    /// `v` is a 32-bit integer compare's mask (gl_FrontFacing's in a
    /// mediump shader, [`mask_colour`]).
    /// Also a boolean the walk folded (0 or ~0), its `inot`, and a 32-bit
    /// uniform word read as a boolean (case 112's `uniform bool`, whose
    /// word Mesa's `bcsel_pan` tests as it is, intbig_case112.stderr).
    pub(super) fn mask_lane(&self, v: Val) -> bool {
        match v {
            Val::Const(c) => c == 0 || c == u32::MAX,
            Val::Lane(n, 0) => matches!(
                self.nir.nodes[n as usize],
                NirNode { kind: Kind::Alu(Alu::Icmp(_) | Alu::Inot) | Kind::Uniform { .. }, bits: 32, width: 1, .. }
            ),
            _ => false,
        }
    }

    /// `v` is a mediump shader's 32-bit select of two constants on a
    /// boolean ([`Fs::mask_lane`], [`Fs::mask16`]): a value of no precision
    /// (lower_precision lowers no operation of constants and booleans), so
    /// a sum of two stays fp32 and is narrowed at the store
    /// (intbool_76_boolany: `CSEL.u32.eq` of `u_b ? 0.5 : 0.0`, the
    /// `FADD.f32` of the three, then `FADD.f32 r0.h0`).
    pub(super) fn select32(&self, v: Val) -> bool {
        matches!(self.alu_of(v), Some((Alu::Bcsel, [_, Val::Const(_), Val::Const(_)]) | (Alu::B2f, _)))
            && matches!(v, Val::Lane(n, _) if self.nir.nodes[n as usize].bits == 32)
            && !self.prec.highp
    }

    /// `v` is a 16-bit boolean of a mediump shader: an fp16 compare's mask,
    /// the `ior` / `iand` / `ixor` of such masks ([`Fs::mask_op`],
    /// [`Fs::int_lane`]), the equality of two (`bvec == bvec`), or the
    /// `inot` of a compare Mesa keeps ([`Fs::int_lane`]'s `fneu` of a load
    /// whose other lanes are compared too).
    pub(super) fn mask16(&self, v: Val) -> bool {
        matches!(v, Val::Lane(n, 0) if match self.nir.nodes[n as usize] {
            NirNode {
                kind: Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_) | Alu::Ior | Alu::Iand | Alu::Ixor | Alu::Inot),
                bits: 16,
                width: 1,
                ..
            } => true,
            /* or a select of two such masks on one (`in0 ? in1 : in2` of
             * bools, fselect.rs `select`) */
            NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 16, width: 1, src: [c, y, z] } => {
                self.mask16(c) && self.mask16(y) && self.mask16(z)
            }
            _ => false,
        }) && !self.prec.highp
    }

    /// `v` is the `b2f` of a 16-bit mask ([`Fs::mask16`]) at either width
    /// (the walk's `bcsel(m, 1.0, 0.0)` at 32 bits, a product of two at
    /// 16): Some(the mask).
    pub(super) fn cmp_select(&self, v: Val) -> Option<Val> {
        match self.alu_of(v) {
            Some((Alu::B2f, [m, ..])) if self.mask16(m) => Some(m),
            _ => None,
        }
    }

    /// [`Fs::cmp_select`] at 32 bits: a `?:` of a mediump compare.
    pub(super) fn cmp_select32(&self, v: Val) -> bool {
        self.cmp_select(v).is_some() && matches!(v, Val::Lane(n, _) if self.nir.nodes[n as usize].bits == 32)
    }

    /// `iand` of two 16-bit masks: `iand(flt(a, c), flt(b, c))` is
    /// `flt(fmax(a, b), c)` (nir_opt_algebraic.py:1159), else the 16-bit
    /// `iand` ([`Fs::mask_op`]).
    pub(super) fn and_masks(&mut self, a: Val, b: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        if let (Some((Alu::Fcmp(Cmpf::Lt), [x, c @ Val::Const(_), _])), Some((Alu::Fcmp(Cmpf::Lt), [y, d, _]))) =
            (self.alu_of(a), self.alu_of(b))
        {
            if c == d {
                let m = self.node(Alu::Fmax, [x, y, u], at)?;
                return self.node(Alu::Fcmp(Cmpf::Lt), [m, c, u], at);
            }
        }
        /* `iand(flt(a, b), flt(a, c))` is `flt(a, fmin(b, c))`
         * (nir_opt_algebraic.py:1157, `nnan` in a GL shader):
         * deqp_intval3_opfs_logical_and_bool's `v_in0.z > 0.0 && v_in1.x >
         * 0.0`, `FMIN.v2f16 r0, r0^.h00, r1^.h00` then one
         * `FCMP_OR.v2f16.lt.f1` against 0.0 */
        if let (Some((Alu::Fcmp(Cmpf::Lt), [x, b0, _])), Some((Alu::Fcmp(Cmpf::Lt), [y, c0, _]))) =
            (self.alu_of(a), self.alu_of(b))
        {
            if x == y && !matches!(b0, Val::Const(_)) && !matches!(c0, Val::Const(_)) {
                let m = self.node(Alu::Fmin, [b0, c0, u], at)?;
                return self.node(Alu::Fcmp(Cmpf::Lt), [x, m, u], at);
            }
        }
        self.mask_op(Alu::Iand, a, b, at)
    }

    /// `ior` of two 16-bit masks of a `||`: the constant first, `flt(c, a)
    /// | flt(c, b)` is `flt(c, fmax(a, b))` (deqp_intval4_logical_or_fs:
    /// `FMAX.v2f16`, then `FCMP_OR.v2f16.lt`); the constant second, `flt(a,
    /// c) | flt(b, c)` is `flt(fmin(a, b), c)`, the mirror of
    /// [`Fs::and_masks`] (nir_opt_algebraic.py:1158-1165). Else the 16-bit
    /// `ior` ([`Fs::mask_op`]).
    pub(super) fn logic_masks(&mut self, op: Alu, a: Val, b: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        if op == Alu::Iand {
            return self.and_masks(a, b, at);
        }
        if let (Some((Alu::Fcmp(Cmpf::Lt), [c @ Val::Const(_), x, _])), Some((Alu::Fcmp(Cmpf::Lt), [d, y, _]))) =
            (self.alu_of(a), self.alu_of(b))
        {
            if c == d && !matches!(x, Val::Const(_)) && !matches!(y, Val::Const(_)) {
                let m = self.node(Alu::Fmax, [x, y, u], at)?;
                return self.node(Alu::Fcmp(Cmpf::Lt), [c, m, u], at);
            }
        }
        if let (Some((Alu::Fcmp(Cmpf::Lt), [x, c @ Val::Const(_), _])), Some((Alu::Fcmp(Cmpf::Lt), [y, d, _]))) =
            (self.alu_of(a), self.alu_of(b))
        {
            if c == d {
                let m = self.node(Alu::Fmin, [x, y, u], at)?;
                return self.node(Alu::Fcmp(Cmpf::Lt), [m, c, u], at);
            }
        }
        self.mask_op(op, a, b, at)
    }

    /// The operand `x` and the bound `k` of mask `m` when it is a link of
    /// dEQP's uniform check, `abs(u - K) < 0.05` of one element of a
    /// uniform array ([`Fs::chain_mask`]), and the element's kind: 0 a
    /// float whose `K` is 0.0 (`fabs(u)`), 1 a float's `fabs(fadd(u, -K))`,
    /// 2 a `vec4`'s tree of four such lanes ([`Fs::cmp_product`]'s
    /// `fmax(fmax(w, z), fmax(x, y))`), 3 the same of a 2D look-up's
    /// texels, 4 a `mat4`'s tree of four `vec4` trees whose `K` are 0.0,
    /// [`LINK_ARR_MAT4`] the same with other `K`s.
    pub(super) fn chain_leaf(&self, m: Val) -> Option<(Val, Val, u8)> {
        if !self.mask16(m) {
            return None;
        }
        let (Alu::Fcmp(Cmpf::Lt), [x, k @ Val::Const(_), _]) = self.alu_of(m)? else { return None };
        /* a struct member's (F2C-3): its fp32 words narrowed */
        if let Some(kind) = self.narrowed_link(x).filter(|_| self.link_bare(x).is_some()) {
            return Some((x, k, kind));
        }
        /* (a cube map's look-ups compared this way have no reference:
         * deqp_texcoord_uapi_struct_cube keeps its text) */
        let tex2d = |v: Val| {
            self.texel16(v)
                && self
                    .texel(v)
                    .and_then(|(j, _)| self.look_ups.get(j))
                    .is_some_and(|t| t.cube.is_none() && !t.fetch && !t.array && !t.d3 && !t.shadow)
        };
        let lane = |v: Val| match self.alu_of(v) {
            Some((Alu::Fabs, [y, ..])) => match self.alu_of(y) {
                None if self.uniform_dword(y).is_some() => Some(0),
                Some((Alu::Fadd, [u, Val::Const(_), _]))
                    if self.alu_of(u).is_none() && self.uniform_dword(u).is_some() =>
                {
                    Some(1)
                }
                /* a 2D look-up's fp16 texel, with or without its `K` */
                None if tex2d(y) => Some(3),
                Some((Alu::Fadd, [t, Val::Const(_), _])) if self.alu_of(t).is_none() && tex2d(t) => Some(3),
                _ => None,
            },
            _ => None,
        };
        /* a `vec4`'s tree: four lanes, all a uniform's (2; 0 when every
         * `K` is 0.0) or all texels (3) */
        let vec4 = |v: Val| -> Option<u8> {
            let (Alu::Fmax, [p, q, _]) = self.alu_of(v)? else { return None };
            let (mut texels, mut bare) = (0, 0);
            for h in [p, q] {
                let (Alu::Fmax, [a, b, _]) = self.alu_of(h)? else { return None };
                for l in [lane(a)?, lane(b)?] {
                    texels += usize::from(l == 3);
                    bare += usize::from(l == 0);
                }
            }
            match (texels, bare) {
                (0, 4) => Some(0),
                (0, _) => Some(2),
                (4, _) => Some(3),
                _ => None,
            }
        };
        let kind = match self.alu_of(x)? {
            (Alu::Fabs, _) => lane(x).filter(|&k| k != 3)?,
            (Alu::Fmax, [p, q, _]) => match vec4(x) {
                Some(3) => 3,
                Some(_) => 2,
                /* a `mat4`'s tree of its four columns' ([`Fs::cmp_product`]):
                 * every `K` 0.0 (4), or every `K` another ([`LINK_ARR_MAT4`],
                 * deqp_fclane3_uapi_mat_array; a column of zeros beside
                 * columns of other `K`s has no reference) */
                None => {
                    let mut zeros = 0;
                    for h in [p, q] {
                        let (Alu::Fmax, [a, b, _]) = self.alu_of(h)? else { return None };
                        for c in [vec4(a)?, vec4(b)?] {
                            match c {
                                0 => zeros += 1,
                                2 => {}
                                _ => return None,
                            }
                        }
                    }
                    match zeros {
                        4 => 4,
                        0 => LINK_ARR_MAT4,
                        _ => return None,
                    }
                }
            },
            _ => return None,
        };
        Some((x, k, kind))
    }

    /// The kind of link ([`Fs::chain_leaf`]) whose operand `x` is dEQP's
    /// check of a uniform struct's member, its lanes fp32 words Mesa
    /// narrows (`fabs(fadd(f2f16(W), -K))`, [`Fs::narrowed_uniform`]), each
    /// word a load of its own: [`LINK_FLOAT`] one lane, [`LINK_VEC2`] and
    /// [`LINK_VEC4`] the trees [`Fs::cmp_product`] makes of a vector's
    /// lanes in its words' order (`fmax(x, y)`, `fmax(fmax(w, z), fmax(x,
    /// y))`), [`LINK_MAT2`] the `fmax` of its two columns' `vec2` trees,
    /// [`LINK_MAT4`] `fmax(fmax(c3, c2), fmax(c0, c1))` of its columns'
    /// `vec4` trees. A `K` of 0.0 leaves no `fadd` (`fabs(f2f16(W))`): a
    /// link's lanes are all checked against 0.0 or none is
    /// ([`Fs::link_bare`]; dEQP's `value.initial` programs, measured on
    /// tools/mali/testdata/deqp_cf1_uapi_*).
    pub(super) fn narrowed_link(&self, x: Val) -> Option<u8> {
        if self.narrowed_lane(x).is_some() {
            return Some(LINK_FLOAT);
        }
        if self.narrowed_vec(x, 2).is_some() {
            return Some(LINK_VEC2);
        }
        if self.narrowed_vec(x, 4).is_some() {
            return Some(LINK_VEC4);
        }
        let (Alu::Fmax, [p, q, _]) = self.alu_of(x)? else { return None };
        if let (Some(c0), Some(c1)) = (self.narrowed_vec(p, 2), self.narrowed_vec(q, 2)) {
            return (c0 < c1).then_some(LINK_MAT2);
        }
        let (Some((Alu::Fmax, [c3, c2, _])), Some((Alu::Fmax, [c0, c1, _]))) = (self.alu_of(p), self.alu_of(q)) else {
            return None;
        };
        let col = |v: Val| self.narrowed_vec(v, 4);
        let (d0, d1, d2, d3) = (col(c0)?, col(c1)?, col(c2)?, col(c3)?);
        (d0 < d1 && d1 < d2 && d2 < d3).then_some(LINK_MAT4)
    }

    /// Whether the lanes of the struct-member link operand `x`
    /// ([`Fs::narrowed_link`]) are checked against 0.0, each the bare
    /// `fabs(f2f16(W))`; false where some are and some are not (a matrix
    /// with a 0.0 among other constants: the lane beside it keeps its
    /// `fadd`, deqp_newtext_ftl_struct_in_array_both).
    pub(super) fn link_bare(&self, x: Val) -> Option<bool> {
        match self.alu_of(x)? {
            (Alu::Fmax, [p, q, _]) => {
                let (a, b) = (self.link_bare(p)?, self.link_bare(q)?);
                Some(a && b)
            }
            (Alu::Fabs, [y, ..]) => Some(!matches!(self.alu_of(y), Some((Alu::Fadd, _)))),
            _ => None,
        }
    }

    /// The front-end dword of the struct member's word whose narrowed lane
    /// `v` checks: `fabs(fadd(f2f16(W), -K))`, or `fabs(f2f16(W))` where
    /// `K` is 0.0.
    pub(super) fn narrowed_lane(&self, v: Val) -> Option<u16> {
        let (Alu::Fabs, [y, ..]) = self.alu_of(v)? else { return None };
        let w = match self.alu_of(y)? {
            (Alu::Fadd, [w, Val::Const(_), _]) => w,
            _ => y,
        };
        match self.narrowed_uniform(w)? {
            Val::Lane(n, _) => match self.nir.nodes[n as usize].kind {
                Kind::Uniform { dword, comps: 1 } => Some(dword),
                _ => None,
            },
            _ => None,
        }
    }

    /// `v` is [`Fs::cmp_product`]'s tree of a `vec2` (`fmax(x, y)`) or a
    /// `vec4` (`fmax(fmax(w, z), fmax(x, y))`) of narrowed lanes
    /// ([`Fs::narrowed_lane`]) of consecutive words: Some(x's dword).
    pub(super) fn narrowed_vec(&self, v: Val, lanes: u16) -> Option<u16> {
        let (Alu::Fmax, [p, q, _]) = self.alu_of(v)? else { return None };
        let pair = |v: Val| -> Option<(u16, u16)> {
            let (Alu::Fmax, [a, b, _]) = self.alu_of(v)? else { return None };
            Some((self.narrowed_lane(a)?, self.narrowed_lane(b)?))
        };
        match lanes {
            2 => {
                let (x, y) = (self.narrowed_lane(p)?, self.narrowed_lane(q)?);
                (y == x + 1).then_some(x)
            }
            4 => {
                let ((w, z), (x, y)) = (pair(p)?, pair(q)?);
                (y == x + 1 && z == x + 2 && w == x + 3).then_some(x)
            }
            _ => None,
        }
    }

    /// The tree of a chain of struct-member links ([`Fs::narrowed_link`]):
    /// the association `nir_opt_algebraic` leaves, measured on Mesa 26.2.1's
    /// drm-shim (NIR_DEBUG=print_fs, the tree before `nir_opt_vectorize`) for
    /// every chain of `float` and `vec4` members of two to six links and 24
    /// of seven to nine, and found to be this model of the GL front end's
    /// optimisation loop: the chain is `fmul(r, F_i)` per link; a pass of
    /// the loop walks the instructions last first (nir_search.c:879-888)
    /// and pushes the users of each replaced value to the tail (:603-637);
    /// `fmul(b2f(a), b)` is `bcsel(a, fcanonicalize(b), 0.0)` (nir_opt_
    /// algebraic.py:1695) once the link's factor is one `b2f`, which takes
    /// [`link_ready`] passes; the `fcanonicalize` goes on the pass after
    /// (a value nothing pushes); `bcsel(a, bcsel(b, c, d), d)` is
    /// `bcsel(iand(a, b), c, d)` (:2486) only when the inner select is used
    /// once and both `d`s are one value, so a select made in a pass, whose
    /// 0.0 is a constant of its own until `nir_opt_cse`, joins on the next.
    /// The `iand`s become the `fmax` tree in their own shape (:1159).
    /// `kinds` in source order; None past [`MAX_SEL_LEAVES`] or the model's
    /// bounds.
    pub(super) fn chain_tree(kinds: &[u8]) -> Option<ChainTree> {
        const L: u8 = u8::MAX;
        const CAP: usize = 96;
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Op {
            Fmul,
            Fc,
            Bcsel,
        }
        #[derive(Clone, Copy)]
        struct I {
            op: Op,
            src: u8,
            link: u8,
            cond: u8,
            d: u16,
            removed: bool,
        }
        let n = kinds.len();
        if !(2..=MAX_SEL_LEAVES).contains(&n) {
            return None;
        }
        let none = I { op: Op::Fmul, src: L, link: 0, cond: 0, d: 0, removed: true };
        let mut ins = [none; CAP];
        let mut order = [0u8; CAP];
        let (mut nins, mut nord) = (0usize, 0usize);
        let mut t = ChainTree { node: [(0, 0); MAX_CHAIN_NODES], n: 0, root: 0 };
        let mut root = L;
        for (i, &k) in kinds.iter().enumerate() {
            link_ready(k)?;
            ins[nins] = I { op: Op::Fmul, src: root, link: i as u8, cond: 0, d: 0, removed: false };
            order[nord] = nins as u8;
            root = nins as u8;
            nins += 1;
            nord += 1;
        }
        let users =
            |ins: &[I; CAP], nins: usize, x: u8| ins[..nins].iter().filter(|v| !v.removed && v.src == x).count();
        for pass in 1..=16u8 {
            /* nir_opt_dce, nir_opt_cse: the dead go, the 0.0s are one */
            loop {
                let mut gone = false;
                for j in 0..nins {
                    if !ins[j].removed && j as u8 != root && users(&ins, nins, j as u8) == 0 {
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
            /* the worklist: (instruction, pushed by a replacement) */
            let mut wl = [(0u8, false); 4 * CAP];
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
                let mut made = [L; 2];
                let new = match v.op {
                    Op::Fmul if link_ready(kinds[v.link as usize])? <= pass => {
                        if nins + 2 > CAP || t.n >= MAX_CHAIN_NODES {
                            return None;
                        }
                        ins[nins] = I { op: Op::Fc, src: v.src, link: 0, cond: 0, d: 0, removed: false };
                        t.node[t.n] = (v.link, u8::MAX);
                        ins[nins + 1] =
                            I { op: Op::Bcsel, src: nins as u8, link: 0, cond: t.n as u8, d: fresh, removed: false };
                        fresh += 1;
                        t.n += 1;
                        made = [nins as u8, nins as u8 + 1];
                        nins += 2;
                        nins as u8 - 1
                    }
                    Op::Fc if !pushed => v.src,
                    Op::Bcsel if v.src != L => {
                        let y = ins[v.src as usize];
                        if y.op != Op::Bcsel || y.removed || users(&ins, nins, v.src) != 1 || y.d != v.d {
                            continue;
                        }
                        if nins + 1 > CAP || t.n >= MAX_CHAIN_NODES {
                            return None;
                        }
                        t.node[t.n] = (v.cond, y.cond);
                        ins[nins] = I { op: Op::Bcsel, src: y.src, link: 0, cond: t.n as u8, d: v.d, removed: false };
                        t.n += 1;
                        made = [nins as u8, L];
                        nins += 1;
                        nins as u8 - 1
                    }
                    _ => continue,
                };
                /* the new instructions stand before the one they replace */
                let k = made.iter().filter(|&&m| m != L).count();
                if nord + k > CAP {
                    return None;
                }
                order.copy_within(at..nord, at + k);
                for (o, &m) in order[at..at + k].iter_mut().zip(made.iter().filter(|&&m| m != L)) {
                    *o = m;
                }
                nord += k;
                for j in 0..nins {
                    if !ins[j].removed && ins[j].src == x {
                        ins[j].src = new;
                        if ins[j].op != Op::Fc {
                            if tail >= wl.len() {
                                return None;
                            }
                            wl[tail] = (j as u8, true);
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
            if r.op == Op::Bcsel && r.src == L {
                t.root = r.cond;
                return Some(t);
            }
        }
        None
    }

    /// The one mask of a chain of dEQP's uniform checks, `result *=
    /// compare(u_var[i], K)` element after element (`leaves`, the compares'
    /// masks in source order): `bcsel(a, bcsel(b, c, 0.0), 0.0)` is
    /// `bcsel(iand(a, b), c, 0.0)` (nir_opt_algebraic.py's `bcsel(a,
    /// bcsel(b, c, d), d)`) and `iand(flt(x, k), flt(y, k))` is `flt(fmax(x,
    /// y), k)` (:1159), so the chain is one compare of one `fmax` tree. The
    /// tree's association is the order Mesa's rules met the links in, not
    /// the walk's, measured on Mesa 26.2.1's drm-shim (docs/notes/
    /// mali-fcf2c-lowering.md section 10): the elements pair from the
    /// last one down, a pair `fmax(e[i + 1], e[i])`, the pairs joined
    /// higher first, and the element left over joined last, second: the
    /// first element (deqp_uniarray_api_float: `fmax(fmax(e2, e1), e0)`;
    /// deqp_fcf2c_arr_vec4_fs the same of three `vec4` trees), but the last
    /// one where the elements are bare `fabs(u)` (a float compared with 0.0:
    /// deqp_fcf2c_arr_float_initial_fs's `FMAX.v2f16 r0, u2.w1.abs.h00,
    /// u2.w0.abs.h00`, `FMAX.v2f16 r0, r0^.h00, u3.w0.abs.h00`). None: a
    /// chain no reference or probe measured (mixed kinds or bounds, more
    /// elements), which keeps its nested selects and their refusal.
    pub(super) fn chain_mask(&mut self, leaves: &[Val], at: usize) -> Result<Option<Val>, MaliError> {
        let u = Val::Undef;
        let mut x = [u; MAX_SEL_LEAVES];
        let mut kinds = [0u8; MAX_SEL_LEAVES];
        let Some((_, k, kind)) = leaves.first().and_then(|&m| self.chain_leaf(m)) else { return Ok(None) };
        let member = link_ready(kind).is_some();
        for ((o, kd), &m) in x.iter_mut().zip(kinds.iter_mut()).zip(leaves) {
            match self.chain_leaf(m) {
                /* a struct's members, of any of their kinds, one bound */
                Some((e, kk, d)) if kk == k && member && link_ready(d).is_some() => (*o, *kd) = (e, d),
                Some((e, kk, d)) if kk == k && d == kind => *o = e,
                _ => return Ok(None),
            }
        }
        let n = leaves.len();
        if n < 2 {
            return Ok(None);
        }
        /* struct members: the measured model's tree ([`Fs::chain_tree`]),
         * each join made after both its operands; the links all checked
         * against 0.0 or none (a chain of both has no reference) */
        if member {
            let bare = self.link_bare(x[0]);
            if bare.is_none() || x[..n].iter().any(|&e| self.link_bare(e) != bare) {
                return Ok(None);
            }
            let Some(t) = Self::chain_tree(&kinds[..n]) else { return Ok(None) };
            let mut made = [u; MAX_CHAIN_NODES];
            let mut stack = [(t.root, false); MAX_CHAIN_NODES];
            let mut top = 1usize;
            while top > 0 {
                let (i, open) = stack[top - 1];
                let (a, b) = t.node[i as usize];
                if b == u8::MAX {
                    made[i as usize] = x[a as usize];
                    top -= 1;
                } else if open {
                    made[i as usize] = self.node(Alu::Fmax, [made[a as usize], made[b as usize], u], at)?;
                    top -= 1;
                } else {
                    if top + 2 > MAX_CHAIN_NODES {
                        return Ok(None);
                    }
                    stack[top - 1].1 = true;
                    stack[top] = (b, false);
                    stack[top + 1] = (a, false);
                    top += 2;
                }
            }
            return Ok(Some(self.node(Alu::Fcmp(Cmpf::Lt), [made[t.root as usize], k, u], at)?));
        }
        if n > MAX_ARRAY_LEAVES {
            return Ok(None);
        }
        /* the element left over: the last of bare lanes, else the first */
        let (lo, odd) = match (n % 2, kind) {
            (0, _) => (0, None),
            (_, 0) => (0, Some(x[n - 1])),
            _ => (1, Some(x[0])),
        };
        let mut tree = u;
        for i in (0..n / 2).rev() {
            let pair = self.node(Alu::Fmax, [x[lo + 2 * i + 1], x[lo + 2 * i], u], at)?;
            tree = if tree == u { pair } else { self.node(Alu::Fmax, [tree, pair, u], at)? };
        }
        if let Some(e) = odd {
            tree = self.node(Alu::Fmax, [tree, e, u], at)?;
        }
        Ok(Some(self.node(Alu::Fcmp(Cmpf::Lt), [tree, k, u], at)?))
    }

    /// `v`, the float of mask `m`, is the first link of a select chain whose
    /// varying the link folded to 1.0.
    pub(super) fn chain_start(&mut self, v: Val, m: Val) {
        if self.nsel_chain < MAX_SEL_CHAIN && self.chain_of(v).is_none() {
            let mut l = [Val::Undef; MAX_SEL_LEAVES];
            l[0] = m;
            self.sel_chain[self.nsel_chain] = (v, l, 1);
            self.nsel_chain += 1;
        }
    }

    /// The leaves of the select chain whose node so far is `v`.
    pub(super) fn chain_of(&self, v: Val) -> Option<usize> {
        self.sel_chain[..self.nsel_chain].iter().position(|e| e.0 == v)
    }

    /// `fmul(b2f(m), b)` where `b` is itself the select of a lane and 0.0
    /// by a compare's mask (`b2f(m0) * v`, [`Fs::op`]), both masks links of
    /// dEQP's uniform check ([`Fs::chain_leaf`]): the select by the chain's
    /// one mask ([`Fs::chain_mask`]), `bcsel(flt(fmax tree, k), v, 0.0)`
    /// (deqp_uniarray_api_float: `FCMP_OR.v2f16.lt.m1`, then `MUX.v2i16 r0,
    /// 0x0, r1^.h00, r0^.h00` of the varying's lane). None: no such chain.
    pub(super) fn chain_fold(&mut self, m: Val, b: Val, at: usize) -> Result<Option<Val>, MaliError> {
        let Some((Alu::Bcsel, [m0, c, Val::Const(0)])) = self.alu_of(b) else { return Ok(None) };
        if !matches!(b, Val::Lane(n, _) if self.nir.nodes[n as usize].bits == 16) {
            return Ok(None);
        }
        let (slot, mut leaves, n) = match self.chain_of(b) {
            Some(i) => (i, self.sel_chain[i].1, self.sel_chain[i].2 as usize),
            None => {
                let mut l = [Val::Undef; MAX_SEL_LEAVES];
                l[0] = m0;
                (self.nsel_chain, l, 1)
            }
        };
        if n >= MAX_SEL_LEAVES || slot >= MAX_SEL_CHAIN {
            return Ok(None);
        }
        leaves[n] = m;
        let Some(mask) = self.chain_mask(&leaves[..n + 1], at)? else { return Ok(None) };
        let r = self.node(Alu::Bcsel, [mask, c, Val::Const(0)], at)?;
        self.sel_chain[slot] = (r, leaves, (n + 1) as u8);
        self.nsel_chain = self.nsel_chain.max(slot + 1);
        Ok(Some(r))
    }

    /// The same chain once the link folded the varying to 1.0
    /// ([`Fs::link_one`]): `x`, the chain so far (`b2f` of its mask), times
    /// the float of the next compare `y` is the `b2f` of the chain's one
    /// mask, the tree the shader object's rules left (the link's constant
    /// arrives after them; deqp_fcf2c_arr_vec4_fs: `FCMP_OR.v2f16.lt.f1`
    /// of `fmax(fmax(e2, e1), e0)`). None: `x` is no such chain.
    pub(super) fn chain_product(&mut self, x: Val, y: Val, at: usize) -> Result<Option<Val>, MaliError> {
        let (Some(i), Some(m)) = (self.chain_of(x), self.cmp_select(y)) else { return Ok(None) };
        let (mut leaves, n) = (self.sel_chain[i].1, self.sel_chain[i].2 as usize);
        if n >= MAX_SEL_LEAVES {
            return Err(MaliError::ColourForm);
        }
        leaves[n] = m;
        /* a chain with no measured tree was refused as the shader object's
         * nested selects: the same text here */
        let mask = self.chain_mask(&leaves[..n + 1], at)?.ok_or(MaliError::ColourForm)?;
        let r = self.node(Alu::B2f, [mask, Val::Undef, Val::Undef], at)?;
        self.sel_chain[i] = (r, leaves, (n + 1) as u8);
        Ok(Some(r))
    }

    /// The value `v` selects, its masks in source order and where each
    /// mask's factor was multiplied in (an IR instruction; a mask of an
    /// earlier chain or product stands where its node does), when `v` is a
    /// product of dEQP's uniform check so far ([`Fs::mix_product`]): a
    /// varying's lane as loaded or 1.0 (no mask yet), a select chain's node
    /// ([`Fs::chain_fold`], [`Fs::chain_product`]), a nested select of a
    /// lane by 16-bit masks, the float of one 16-bit mask or of 32-bit
    /// booleans ([`Fs::bool_product`]'s leaves), the select of a lane by
    /// 32-bit booleans ([`Fs::lane_select_product`]), or an earlier mixed
    /// product. The float of one boolean word's `inot` (`bool == false`, a
    /// select with its sides swapped in Mesa's NIR) is none of them.
    pub(super) fn mix_parts(&self, v: Val, depth: u8) -> Option<MixParts> {
        let none =
            MixParts { base: Val::Const(F32_ONE), leaf: [Val::Undef; MAX_MIX_LEAVES], at: [0; MAX_MIX_LEAVES], n: 0 };
        if depth > MAX_MIX_LEAVES as u8 {
            return None;
        }
        if let Some(i) = self.mix_chain[..self.nmix_chain].iter().position(|e| e.0 == v) {
            let e = &self.mix_chain[i];
            return Some(MixParts { base: e.1, leaf: e.2, at: self.mix_at[i], n: e.3 as usize });
        }
        if v == Val::Const(F32_ONE) {
            return Some(none);
        }
        if self.alu_of(v).is_none() && self.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS) {
            return Some(MixParts { base: v, ..none });
        }
        let origin = |m: Val| match m {
            Val::Lane(n, _) => self.origin[n as usize],
            _ => 0,
        };
        let push = |mut p: MixParts, m: Val, at: u16| {
            (p.n < MAX_MIX_LEAVES).then(|| {
                p.leaf[p.n] = m;
                p.at[p.n] = at;
                p.n += 1;
                p
            })
        };
        if let Some(i) = self.chain_of(v) {
            let base = match self.alu_of(v) {
                Some((Alu::Bcsel, [_, b, Val::Const(0)])) => b,
                Some((Alu::B2f, _)) => Val::Const(F32_ONE),
                _ => return None,
            };
            let mut p = MixParts { base, ..none };
            for &m in &self.sel_chain[i].1[..self.sel_chain[i].2 as usize] {
                p = push(p, m, origin(m))?;
            }
            return Some(p);
        }
        if self.bool_chain[..self.nbool_chain].iter().any(|e| e.0 == v) {
            let mut leaves = [Val::Undef; MAX_BOOL_LEAVES];
            let mut n = 0usize;
            self.bool_leaves(v, &mut leaves, &mut n).ok()?;
            let mut p = none;
            for &m in &leaves[..n] {
                p = push(p, m, origin(m))?;
            }
            return Some(p);
        }
        if let Some((m, inv)) = self.bool_float(v) {
            return (!inv).then(|| push(none, m, origin(v))).flatten();
        }
        if let Some(m) = self.cmp_select(v) {
            return push(none, m, origin(v));
        }
        match self.alu_of(v) {
            Some((Alu::Bcsel, [m, b, Val::Const(0)])) if self.mask16(m) || self.bool32(m) => {
                push(self.mix_parts(b, depth + 1)?, m, origin(v))
            }
            _ => None,
        }
    }

    /// `v` is a mixed product's select of a varying's lane
    /// ([`Fs::mix_product`]).
    pub(super) fn mix_select(&self, v: Val) -> bool {
        self.mix_chain[..self.nmix_chain].iter().any(|e| e.0 == v && e.1 != Val::Const(F32_ONE))
            && matches!(v, Val::Lane(n, _) if self.nir.nodes[n as usize].bits == 16)
    }

    /// The uniform lanes the 16-bit compare mask `m` of dEQP's uniform check
    /// reads and whether it compares them with zeros alone (no `fadd`), when
    /// its tree is `fmax`, `fabs` and `fadd` of mediump uniform lanes and
    /// constants under one compare.
    pub(super) fn mix_lanes(&self, m: Val) -> Option<(usize, bool)> {
        fn walk(f: &Fs<'_>, v: Val, n: &mut usize, zero: &mut bool, depth: u8) -> bool {
            if depth > 12 {
                return false;
            }
            match f.alu_of(v) {
                Some((Alu::Fmax, [a, b, _])) => walk(f, a, n, zero, depth + 1) && walk(f, b, n, zero, depth + 1),
                Some((Alu::Fabs, [a, ..])) => walk(f, a, n, zero, depth + 1),
                Some((Alu::Fadd, [a, Val::Const(_), _])) => {
                    *zero = false;
                    walk(f, a, n, zero, depth + 1)
                }
                None if f.uniform_dword(v).is_some() => {
                    *n += 1;
                    true
                }
                _ => false,
            }
        }
        let Some((Alu::Fcmp(Cmpf::Lt), [x, Val::Const(_), _])) = self.alu_of(m) else { return None };
        let (mut n, mut zero) = (0, true);
        (self.mask16(m) && walk(self, x, &mut n, &mut zero, 0)).then_some((n, zero))
    }

    /// `v` is a product of mixed masks ([`Fs::mix_product`]) and its masks
    /// are an arrangement measured byte-equal to Mesa 26.2.1's words
    /// (docs/notes/mali-fcf2c-lowering.md section 10): one compare of a
    /// float, vec2, vec3, vec4, mat2 or mat3 uniform (or of a mat4 with
    /// zeros) and one integer or boolean mask, in either order; dEQP's
    /// `multiple_basic` (a float, an int mask, a mat3, a bool mask);
    /// its `multiple_basic_array` (three floats, then six int and bool
    /// masks); an int mask, a mat4 compared with zeros, an int mask
    /// (deqp_fcf2c_random_42); a `vec3` compare, then two int or bool
    /// masks (deqp_vsuniarr2_bvec3_part); two `mat2` and a `mat3` compared
    /// with zeros, then an int or bool mask (deqp_vsuniarr2_mat2_struct).
    /// Measured on the dEQP-GLES2 cases that needed them and on constructed
    /// programs of the same masks (both variants, the int and bool masks
    /// each of `int`, `ivecN` and `bvecN`; note section 10.3): an int or
    /// bool mask, a `vec4` compare, one bool uniform's word
    /// (uniform_api.random.97); three `mat4` compares, then a word
    /// (random.71); a `mat3` and a `mat2` compare, an int or bool mask, a
    /// `vec3` compare, then an int or bool mask or a word (random.34). The
    /// boolean masks are compares or their logic; one bool uniform's word
    /// (`bool == true`) only where an arrangement names it, last; a word's
    /// `inot` (`bool == false`) is one of two masks only
    /// ([`Fs::mix_product`]). None: `v` is no such product.
    pub(super) fn mix_measured(&self, v: Val) -> Option<bool> {
        let e = self.mix_chain[..self.nmix_chain].iter().find(|e| e.0 == v)?;
        let l = &e.2[..e.3 as usize];
        if l.iter().all(|&m| self.mask16(m)) || !l.iter().any(|&m| self.mask16(m)) {
            return None;
        }
        /* a 16-bit mask's lanes and zeros, None for a 32-bit one; and
         * which masks are one bool uniform's word */
        let mut kind = [None::<(usize, bool)>; MAX_MIX_LEAVES];
        let mut word = [false; MAX_MIX_LEAVES];
        for ((k, w), &m) in kind.iter_mut().zip(word.iter_mut()).zip(l) {
            if self.mask16(m) {
                match self.mix_lanes(m) {
                    Some(x) => *k = Some(x),
                    None => return Some(false),
                }
            } else {
                *w = self.alu_of(m).is_none();
            }
        }
        let f = |i: usize, lanes: usize| matches!(kind[i], Some((n, _)) if n == lanes);
        let int = |i: usize| kind[i].is_none() && !word[i];
        /* a compare of `lanes` lanes with constants other than zeros */
        let fk = |i: usize, lanes: usize| kind[i] == Some((lanes, false));
        /* a word's `inot` below masks of another kind ([`Fs::mix_product`]'s
         * floor): the arrangement measured, uniform_api.random.50's `bvec4`
         * and `bool` against false, then a `mat4` with zeros, an `ivec4`
         * mask and a `vec4` with zeros (deqp_c1_fcf8_random50) */
        let word_not = |m: Val| matches!(self.alu_of(m), Some((Alu::Inot, [w, ..])) if self.alu_of(w).is_none());
        if let Some(k) = l.iter().rposition(|&m| word_not(m)).filter(|&k| l.len() > 2 && k + 1 < l.len()) {
            return Some(
                k == 1 && l.len() == 5 && int(0) && kind[2] == Some((16, true)) && int(3) && kind[4] == Some((4, true)),
            );
        }
        /* the arrangements that end in a word (a word elsewhere is none) */
        let last = l.len() - 1;
        if word[..last].iter().any(|&w| w) {
            return Some(false);
        }
        if word[last] {
            return Some(match l.len() {
                3 => int(0) && fk(1, 4),
                4 => (0..3).all(|i| fk(i, 16)),
                5 => fk(0, 9) && fk(1, 4) && int(2) && fk(3, 3),
                _ => false,
            });
        }
        Some(match l.len() {
            2 => (0..2).any(|i| {
                int(1 - i) && matches!(kind[i], Some((n, zero)) if matches!(n, 1 | 2 | 3 | 4 | 9) || (n == 16 && zero))
            }),
            /* (or a `vec3` compare with constants, then two int or bool
             * masks: deqp_vsuniarr2_bvec3_part) */
            3 => (int(0) && kind[1] == Some((16, true)) && int(2)) || (kind[0] == Some((3, false)) && int(1) && int(2)),
            /* (or two `mat2` and a `mat3` compared with zeros, then an int
             * or bool mask: deqp_vsuniarr2_mat2_struct; the two `mat2`
             * select chains are one `fmax` tree, `fmax(m1, m0)`, before the
             * `mat3`'s `S16_TO_S32`) */
            4 => {
                (f(0, 1) && int(1) && f(2, 9) && int(3))
                    || (kind[0] == Some((4, true))
                        && kind[1] == Some((4, true))
                        && kind[2] == Some((9, true))
                        && int(3))
            }
            /* (or a `mat3` and a `mat2` compare, an int or bool mask, a
             * `vec3` compare and an int or bool mask: random.34) */
            5 => fk(0, 9) && fk(1, 4) && int(2) && fk(3, 3) && int(4),
            9 => (0..3).all(|i| f(i, 1)) && (3..9).all(int),
            _ => false,
        })
    }

    /// `v`, the float of the 16-bit mask `m` (a compare or a product of
    /// compares, [`Fs::cmp_select`]), is the first factor of dEQP's uniform
    /// check whose varying the link folded to 1.0 ([`Fs::link_one`]): the
    /// start of a product [`Fs::mix_product`] reads with its masks in
    /// source order. Mesa's rules made the shader object's tree with the
    /// varying unknown and the link's 1.0 arrives after them, so the masks
    /// pair as in the program that keeps the varying (note section 10.3),
    /// not as [`Fs::cmp_product`] joins two compares' floats. A link of a
    /// select chain is [`Fs::chain_start`]'s.
    pub(super) fn mix_start(&mut self, v: Val, m: Val, at: usize) {
        if self.link_one && self.chain_leaf(m).is_none() && !self.mix_chain[..self.nmix_chain].iter().any(|e| e.0 == v)
        {
            self.mix_note(v, Val::Const(F32_ONE), None, m, at);
        }
    }

    /// `r`, the [`Fs::cmp_product`] of `x` and `y`, where one of them is a
    /// product [`Fs::mix_start`] began: `r` is that product times the
    /// other's mask, recorded with the masks apart, so that a later 32-bit
    /// boolean factor pairs them as Mesa does ([`Fs::mix_product`];
    /// uniform_api.random.34's `mat3`, `mat2`, `int`, `vec3`, `ivec2`: the
    /// `mat2` mask pairs with the `int` one and the `mat3` one joins last,
    /// no `fmax` of the `mat3` and `mat2` trees).
    pub(super) fn mix_extend(&mut self, r: Val, x: Val, y: Val, at: usize) {
        let started =
            |f: &Self, v: Val| f.mix_chain[..f.nmix_chain].iter().any(|e| e.0 == v && e.1 == Val::Const(F32_ONE));
        let (prev, other) = match (started(self, x), started(self, y)) {
            (true, false) => (x, y),
            (false, true) => (y, x),
            _ => return,
        };
        if let Some(m) = self.cmp_select(other) {
            self.mix_note(r, Val::Const(F32_ONE), Some(prev), m, at);
        }
    }

    /// Records `r`, the select of lane `base` by the masks of `prev` (an
    /// earlier such select, or none) and then `leaf`, multiplied in at
    /// `at`, among the products [`Fs::mix_parts`] knows; nothing when the
    /// masks of `prev` are not known or the table is full (the select is
    /// then one mask to a later product, as before).
    pub(super) fn mix_note(&mut self, r: Val, base: Val, prev: Option<Val>, leaf: Val, at: usize) {
        let mut l = [Val::Undef; MAX_MIX_LEAVES];
        let mut ats = [0u16; MAX_MIX_LEAVES];
        let (slot, n) = match prev {
            None => (self.nmix_chain, 0),
            Some(p) => match self.mix_chain[..self.nmix_chain].iter().position(|e| e.0 == p) {
                Some(i) => {
                    l = self.mix_chain[i].2;
                    ats = self.mix_at[i];
                    (i, self.mix_chain[i].3 as usize)
                }
                None => return,
            },
        };
        if slot >= MAX_MIX_CHAIN || n >= MAX_MIX_LEAVES {
            return;
        }
        l[n] = leaf;
        ats[n] = at as u16;
        self.mix_chain[slot] = (r, base, l, (n + 1) as u8);
        self.mix_at[slot] = ats;
        self.nmix_chain = self.nmix_chain.max(slot + 1);
    }

    /// `iand(a, b)` of two masks of dEQP's uniform check, `a` the later
    /// one, standing at `at`: two 16-bit compares are [`Fs::and_masks`]'s,
    /// a 32-bit boolean first widens a 16-bit mask (`S16_TO_S32`,
    /// `LSHIFT_AND.i32`), a 16-bit mask first keeps the `iand` 16 bits wide
    /// (`LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00, r1^`):
    /// `pan_nir_lower_bool_to_bitsize` gives the `iand` its first source's
    /// width and puts the widening right before it.
    pub(super) fn mix_and(&mut self, a: Val, b: Val, at: usize) -> Result<Val, MaliError> {
        let r = match (self.mask16(a), self.mask16(b)) {
            (true, true) => self.and_masks(a, b, at)?,
            (true, false) => self.node(Alu::Iand, [a, b, Val::Undef], at)?,
            _ => self.mask_op(Alu::Iand, a, b, at)?,
        };
        let Val::Lane(id, _) = r else { return Ok(r) };
        self.origin[id as usize] = at as u16;
        let [s0, s1, _] = self.nir.nodes[id as usize].src;
        for v in [s1, s0] {
            /* (so does the `inot` of a `bvec == bvec(false)`, which is a
             * select with its sides swapped until the rule that pairs it
             * writes the `inot`) */
            let w = match (v, self.alu_of(v)) {
                (Val::Lane(w, _), Some((Alu::I2i32, _))) => w,
                (Val::Lane(w, _), Some((Alu::Inot, [m, ..])))
                    if matches!(self.alu_of(m), Some((Alu::Ior, _))) || self.alu_of(m).is_none() =>
                {
                    w
                }
                _ => continue,
            };
            self.origin[w as usize] = at as u16;
            /* a widening the product so far made (for an `iand` now dead)
             * moves to this one */
            /* its dead readers (the `iand`s of the products this one
             * replaces) no longer hold it where they stood */
            let mut dead = [0u16; MAX_MIX_LEAVES];
            let mut nd = 0;
            for (u, _) in self.nir.uses(w) {
                if u != id && nd < dead.len() {
                    dead[nd] = u;
                    nd += 1;
                }
            }
            /* (nor do their own readers, the dead products' floats: a
             * node made after its sources, so one pass in the nodes'
             * order reaches them all) */
            for &u in &dead[..nd] {
                self.origin[u as usize] = self.origin[u as usize].max(at as u16);
                let mut moved = [u; 8];
                let mut nm = 1;
                for k in u as usize + 1..self.nir.n {
                    let reads =
                        self.nir.nodes[k].src.iter().any(|s| matches!(s, Val::Lane(x, _) if moved[..nm].contains(x)));
                    if reads && k != id as usize && matches!(self.nir.nodes[k].kind, Kind::Alu(Alu::B2f | Alu::Bcsel)) {
                        self.origin[k] = self.origin[k].max(at as u16);
                        if nm < moved.len() {
                            moved[nm] = k as u16;
                            nm += 1;
                        }
                    }
                }
            }
            let order = &mut self.nir.order[..self.nir.len];
            let (Some(from), Some(to)) = (order.iter().position(|&x| x == w), order.iter().position(|&x| x == id))
            else {
                continue;
            };
            if from + 1 < to {
                order.copy_within(from + 1..to, from);
                order[to - 1] = w;
            } else if from > to {
                /* back to an `iand` in use again */
                order.copy_within(to..from, to + 1);
                order[to] = w;
            }
        }
        Ok(r)
    }

    /// The product `x * y` of dEQP's uniform check (`result *=
    /// compare_T(u, K)` over floats, ints and bools) whose masks are 16-bit
    /// compares and 32-bit booleans both: the select by the one mask
    /// Mesa's rules leave. The shader object's product is a chain of
    /// selects, `bcsel(m3, bcsel(m2, bcsel(m1, bcsel(m0, v, 0), 0), 0), 0)`
    /// (`fmul(b2f(a), b)`), and nir_opt_algebraic walks it from its last
    /// instruction: `bcsel(a, bcsel(b, c, d), d)` is `bcsel(iand(a, b), c,
    /// d)` pairs the masks from the top, `iand(m3, m2)` and `iand(m1,
    /// m0)`, the later mask first, each `iand` where its later mask's
    /// select stood, and the selects it made are met again in the order it
    /// made them, so the pairs pair in turn and an odd mask at the bottom
    /// joins last (deqp_fcf2c_multi_basic_fs's float, ivec3, mat3, bvec2:
    /// `LSHIFT_AND.i32` of the ivec3's mask and the float's widened, of
    /// the bvec2's and the mat3's widened, then of the two;
    /// deqp_fsunif2_multi_basic_array's nine). None: `x * y` is no such
    /// product, or its masks are all of one width (the chains and products
    /// the other arms make).
    pub(super) fn mix_product(&mut self, x: Val, y: Val, at: usize) -> Result<Option<Val>, MaliError> {
        let one = Val::Const(F32_ONE);
        /* a `bvec == bvec(false)` is the float of `inot(ior(..))`, a mask
         * as any other (deqp_unitype_fsmulti's `LSHIFT_OR.i32 r2, 0x0,
         * 0x0.b00, r2^.not`, then `LSHIFT_AND.i32 r0, r2^, 0x0.b00, r0^`
         * with the mat3's widened mask) */
        /* (one bool word's `== false` is the float of its `inot` too, but
         * a select with its sides swapped in Mesa's NIR, which pairs by
         * another rule: below) */
        let ior_inv = |f: &Self, v: Val| match f.bool_float(v) {
            Some((m, true)) if matches!(f.alu_of(m), Some((Alu::Ior, _))) || f.alu_of(m).is_none() => Some(m),
            _ => None,
        };
        let mut parts = [self.mix_parts(x, 0), self.mix_parts(y, 0)];
        for (i, v) in [x, y].into_iter().enumerate() {
            if let (None, Some(m), Some(_)) = (parts[i], ior_inv(self, v), parts[1 - i]) {
                let not = self.int32(Alu::Inot, [m, Val::Undef, Val::Undef], at)?;
                let mut p = MixParts { base: one, leaf: [Val::Undef; MAX_MIX_LEAVES], at: [0; MAX_MIX_LEAVES], n: 1 };
                p.leaf[0] = not;
                parts[i] = Some(p);
            }
        }
        let [Some(px), Some(py)] = parts else { return Ok(None) };
        let (base, first, mut second) = match (px.base == one, py.base == one) {
            (_, true) => (px.base, px, py),
            (true, false) => (py.base, py, px),
            _ => return Ok(None),
        };
        /* the factor multiplied in here: its mask stands here */
        if second.n == 1 {
            second.at[0] = at as u16;
        }
        let n = first.n + second.n;
        if !(2..=MAX_MIX_LEAVES).contains(&n) {
            return Ok(None);
        }
        let mut l = [Val::Undef; MAX_MIX_LEAVES];
        let mut ats = [0u16; MAX_MIX_LEAVES];
        l[..first.n].copy_from_slice(&first.leaf[..first.n]);
        l[first.n..n].copy_from_slice(&second.leaf[..second.n]);
        ats[..first.n].copy_from_slice(&first.at[..first.n]);
        ats[first.n..n].copy_from_slice(&second.at[..second.n]);
        let wide = l[..n].iter().filter(|&&m| self.mask16(m)).count();
        /* or 32-bit booleans alone times a varying's lane the link keeps
         * (the vertex shader's product of its own compares: the varying
         * is no 1.0), whose leaves pair as [`Fs::bool_product`]'s and
         * whose select is the 16-bit one below
         * (deqp_fsunif5_struct_in_array_both: `FADD.f32 r1.h0, r1^, 0x0.neg`,
         * `MUX.v2i16 r0, 0x0, r1^.h00, r0^.h00`) */
        let bools = wide == 0 && base != one;
        if (wide == 0 && !bools) || wide == n {
            return Ok(None);
        }
        /* one bool word's `inot` (`compare_bool(u, false)`): `bcsel(b, 0.0,
         * x)` in Mesa's NIR, and `bcsel(a, b, bcsel(c, d, b))` is
         * `bcsel(iand(c, inot(a)), d, b)`: beside one 16-bit compare the
         * compare is the first source whichever factor comes first, a
         * 16-bit `iand` (deqp_fcf2c_random_19: `LSHIFT_OR.i32 r1, 0x0,
         * 0x0.b00, u3.w0.not`, `FCMP_OR.v2f16.lt.m1`, `LSHIFT_AND.v2i16 r0,
         * r0^.h00, 0x0.b00, r1^`). With more masks it pairs otherwise
         * (note section 10): no such product is built */
        let word_not = |f: &Self, m: Val| matches!(f.alu_of(m), Some((Alu::Inot, [w, ..])) if f.alu_of(w).is_none());
        /* (or, past two masks, the word's `inot` with 32-bit booleans alone
         * below it and 16-bit or 32-bit masks above: the masks above pair
         * among themselves as below, and their product is the first
         * source of one last `iand` with the booleans' mask, which the
         * walk made before the masks above came (De Morgan's `inot(ior(..))`
         * of a `bvec == bvec(false)` and the word: uniform_api.random.50,
         * deqp_c1_fcf8_random50's `LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00,
         * r1^` of the `mat4`, `ivec4`, `vec4` masks' product and the
         * `LSHIFT_OR.i32 .not` of five words). [`Fs::mix_measured`] lets
         * the measured arrangements through */
        let floor = match l[..n].iter().rposition(|&m| word_not(self, m)) {
            Some(k) if !bools && n > 2 && k + 1 < n && l[..=k].iter().all(|&m| self.bool32(m)) => Some(k + 1),
            _ => None,
        };
        if floor.is_none() && !bools && l[..n].iter().any(|&m| word_not(self, m)) {
            if n != 2 {
                return Ok(None);
            }
            if word_not(self, l[1]) {
                l.swap(0, 1);
                ats.swap(0, 1);
                ats[1] = ats[1].max(ats[0]);
            }
        }
        let (leaves, leaf_at) = (l, ats);
        let mask = match floor {
            None => self.mix_rounds(l, ats, n, bools)?,
            Some(k) => {
                let below = self.mix_rounds(l, ats, k, true)?;
                l.copy_within(k..n, 0);
                ats.copy_within(k..n, 0);
                let above = self.mix_rounds(l, ats, n - k, false)?;
                self.mix_and(above, below, leaf_at[n - 1] as usize)?
            }
        };
        let r = match (base == one, self.mask16(mask)) {
            (true, true) => self.node(Alu::B2f, [mask, Val::Undef, Val::Undef], at)?,
            (true, false) => self.op32(Alu::B2f, [mask, Val::Undef, Val::Undef], at)?,
            /* the 16-bit select of the varying's lane, narrowed alone, by
             * the mask's low half ([`bool_colour`], [`select_highp`]'s
             * store: `FADD.f32 r1.h0, r1^, 0x0.neg`, `MUX.v2i16 r0, 0x0,
             * r1^.h00, r0^.h00`; measured on constructed programs whose
             * vertex shader computes the varying, note section 10) */
            (false, _) => self.node(Alu::Bcsel, [mask, base, Val::Const(0)], at)?,
        };
        /* the product so far gives way to this one */
        let slot =
            self.mix_chain[..self.nmix_chain].iter().position(|e| e.0 == x || e.0 == y).unwrap_or(self.nmix_chain);
        if slot >= MAX_MIX_CHAIN {
            return Ok(None);
        }
        self.mix_chain[slot] = (r, base, leaves, n as u8);
        self.mix_at[slot] = leaf_at;
        self.nmix_chain = self.nmix_chain.max(slot + 1);
        Ok(Some(r))
    }

    /// The mask of the masks `l[..len]` of [`Fs::mix_product`], in
    /// source order, each multiplied in at `ats`: the rounds of Mesa's
    /// `bcsel` rule from the top, each pairing the masks two by two (the
    /// later the first source, standing where its factor did), an odd one
    /// at the bottom joining the next round. `bools`: 32-bit booleans alone
    /// times a varying's lane, where a word's `inot` is the second source.
    fn mix_rounds(
        &mut self,
        mut l: [Val; MAX_MIX_LEAVES],
        mut ats: [u16; MAX_MIX_LEAVES],
        len: usize,
        bools: bool,
    ) -> Result<Val, MaliError> {
        let word_not = |f: &Self, m: Val| matches!(f.alu_of(m), Some((Alu::Inot, [w, ..])) if f.alu_of(w).is_none());
        let mut len = len;
        while len > 1 {
            let mut next = [Val::Undef; MAX_MIX_LEAVES];
            let mut next_at = [0u16; MAX_MIX_LEAVES];
            let mut k = 0;
            let mut i = len;
            while i >= 2 {
                let (a, b) = match (bools && word_not(self, l[i - 1]), word_not(self, l[i - 2])) {
                    (true, false) => (l[i - 2], l[i - 1]),
                    _ => (l[i - 1], l[i - 2]),
                };
                next[k] = self.mix_and(a, b, ats[i - 1] as usize)?;
                next_at[k] = ats[i - 1];
                k += 1;
                i -= 2;
            }
            if i == 1 {
                next[k] = l[0];
                next_at[k] = ats[0];
                k += 1;
            }
            /* `next` is top first; the next round reads bottom first */
            for j in 0..k {
                l[j] = next[k - 1 - j];
                ats[j] = next_at[k - 1 - j];
            }
            len = k;
        }
        Ok(l[0])
    }

    /// The `b2f` of the product of two compare selects `x` and `y`
    /// ([`Fs::cmp_select`]), its masks in Mesa's order. Measured with
    /// NIR_DEBUG=print_fs on the drm-shim (deqp_mixprec_cmpv4, Mesa
    /// 26.2.1): the product of two leaves is `b2f(iand(a, b))`
    /// (nir_opt_algebraic.py:1679) in source order, and so is the product
    /// of two products once both are `b2f`s (deqp_mixprec_cmpmat2, column 0
    /// first). A product of a product still a `fmul` and a leaf is first
    /// `bcsel(leaf, product, 0.0)` (`fmul(b2f(a), b)`), so in a chain
    /// `((l1 * l2) * l3) * l4` the leaves come first: `bcsel(l4, bcsel(l3,
    /// v, 0), 0)` is `bcsel(iand(l4, l3), v, 0)`, which is `iand(iand(l4,
    /// l3), iand(l1, l2))` (cmpv3: `fmax(z, fmax(x, y))`; cmpv4:
    /// `fmax(fmax(w, z), fmax(x, y))`). A chain past four leaves has no
    /// reference; it folds each new leaf in front of the ones before.
    pub(super) fn cmp_product(&mut self, x: Val, y: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        let (Some(a), Some(b)) = (self.cmp_select(x), self.cmp_select(y)) else {
            return Err(MaliError::Defect(Defect::IrIndex));
        };
        let entry = |f: &Self, v: Val| f.cmp_chain[..f.ncmp_chain].iter().find(|e| e.0 == v).copied();
        let level =
            |f: &Self, v: Val| f.cmp_chain[..f.ncmp_chain].iter().position(|e| e.0 == v).map_or(0, |i| f.cmp_level[i]);
        let (lx, ly) = (level(self, x), level(self, y));
        let (mask, leaves, base, lv) = match (entry(self, x), entry(self, y)) {
            (Some((_, lx, bx)), None) | (None, Some((_, lx, bx))) => {
                let leaf = if entry(self, x).is_some() { b } else { a };
                let leaves = match lx {
                    Val::Undef => leaf,
                    l => self.and_masks(leaf, l, at)?,
                };
                (self.and_masks(leaves, bx, at)?, leaves, bx, 1)
            }
            /* the same chain one level up: a product of products times
             * one more product (`compare_mat4`'s `((c0 * c1) * c2) * c3` of
             * `compare_vec4` results) folds the later factors in front,
             * `iand(iand(c3, c2), iand(c0, c1))`
             * (deqp_fcf2c_arr_mat4_initial_fs: `FMAX.v2f16 r0, r0^.h00,
             * r1^.h00` of columns 0 and 1, `FMAX.v2f16 r1, r3^.h00, r2^.h00`
             * of 3 and 2, `FMAX.v2f16 r0, r1^.h00, r0^.h00`) */
            (Some((_, l, bx)), Some(_)) if lx == ly + 1 => {
                /* the first two factors' `fmax` stands with the chain's
                 * other joins, after the last factor's own tree (the
                 * rules make it where the chain's last product is) */
                if let (Some((_, [Val::Lane(n, _), ..])), Val::Lane(yn, _)) = (self.alu_of(bx), y) {
                    /* where the last factor's own tree ends, after it
                     * ([`Nir::order`]; the pair graph's nodes of one key
                     * stand in the order they are made, the factor's first) */
                    let to = self.origin[yn as usize];
                    self.origin[n as usize] = to;
                    /* (with the shorter chains' nodes that read it, which
                     * nothing reads any more: a node stands no later than
                     * its first reader, [`walk`]) */
                    const MOVED: u16 = u16::MAX;
                    for k in n as usize + 1..self.nir.n {
                        let moved =
                            |v: &Val| matches!(*v, Val::Lane(m, _) if m == n || self.origin[m as usize] == MOVED);
                        if self.nir.nodes[k].src.iter().any(moved) {
                            self.origin[k] = MOVED;
                        }
                    }
                    for o in self.origin[n as usize + 1..self.nir.n].iter_mut().filter(|o| **o == MOVED) {
                        *o = to;
                    }
                    let len = self.nir.len;
                    if let Some(from) = self.nir.order[..len].iter().position(|&x| x == n) {
                        self.nir.order.copy_within(from + 1..len, from);
                        self.nir.order[len - 1] = n;
                    }
                }
                let leaves = match l {
                    Val::Undef => b,
                    l => self.and_masks(b, l, at)?,
                };
                (self.and_masks(leaves, bx, at)?, leaves, bx, lx)
            }
            _ => {
                let m = self.and_masks(a, b, at)?;
                (m, u, m, lx.max(ly) + 1)
            }
        };
        let r = self.node(Alu::B2f, [mask, u, u], at)?;
        if entry(self, r).is_none() {
            /* the table keeps the latest products: a factor is a product
             * made shortly before its own (dEQP's compare_mat4 reads the
             * fifteen of its columns), so the oldest gives way. A shader
             * whose struct holds more than [`MAX_CMP_CHAIN`] products
             * (array_in_struct.mat4_mat2: a `mat4`, a `mat2`, three `mat4`,
             * then `mat2`s) kept the first ones instead, and a later
             * `mat2`'s second column, no product to the table, joined in
             * front of the first: `fmax(c1, c0)`, no link of
             * [`Fs::narrowed_link`], so [`Fs::chain_product`] had no mask
             * (deqp_cf2b_chainprod_array: `FMAX.v2f16 r3, r3^.h00, r4^.h00`
             * of columns 0 and 1 for every `mat2`) */
            if self.ncmp_chain == MAX_CMP_CHAIN {
                self.cmp_chain.copy_within(1.., 0);
                self.cmp_level.copy_within(1.., 0);
                self.ncmp_chain -= 1;
            }
            self.cmp_chain[self.ncmp_chain] = (r, leaves, base);
            self.cmp_level[self.ncmp_chain] = lv;
            self.ncmp_chain += 1;
        }
        Ok(r)
    }

    /// `v` is the float of a 32-bit boolean: `b2f(m)`, or `bcsel(m, 1.0,
    /// 0.0)`, or `bcsel(m, 0.0, 1.0)` (the walk's `b2f(inot(m))` with the
    /// `inot` folded into the select, a `bool == false`): Some((m, whether
    /// inverted)).
    pub(super) fn bool_float(&self, v: Val) -> Option<(Val, bool)> {
        if !matches!(v, Val::Lane(n, _) if self.nir.nodes[n as usize].bits == 32) {
            return None;
        }
        match self.alu_of(v) {
            Some((Alu::B2f, [m, ..])) if self.bool32(m) => Some((m, false)),
            Some((Alu::Bcsel, [m, Val::Const(F32_ONE), Val::Const(0)])) if self.bool32(m) => Some((m, false)),
            Some((Alu::Bcsel, [m, Val::Const(0), Val::Const(F32_ONE)])) if self.bool32(m) => Some((m, true)),
            _ => None,
        }
    }

    /// The product of two 32-bit booleans' floats `x` and `y` (each a
    /// `b2f`, or such a product): the float of the `iand` of their masks
    /// (nir_opt_algebraic.py:1679), the leaves in source order paired in
    /// [`Fs::mix_product`]'s rounds: each round pairs from the top, the
    /// later leaf the first operand, and the one left over at the bottom
    /// joins the next. Measured (dEQP's `result *= compare(..)` chains):
    /// three leaves are `iand(iand(m2, m1), m0)` (deqp_fsunif_arr_ivec4),
    /// six `iand(iand(iand(m5, m4), iand(m3, m2)), iand(m1, m0))`
    /// (deqp_fsunif5_struct_in_array_fs), eight `iand(iand(iand(m7, m6),
    /// iand(m5, m4)), iand(iand(m3, m2), iand(m1, m0)))`
    /// (deqp_fsunif_struct_int_ivec4), nine the same with `m0` joined last
    /// (deqp_fsunif5_nested_fs). The trees of the shorter products the walk
    /// made before are left to the dead code.
    pub(super) fn bool_product(&mut self, x: Val, y: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        let mut leaves = [u; MAX_BOOL_LEAVES];
        let mut n = 0usize;
        let mut factors = [u; 2];
        for (i, v) in [x, y].into_iter().enumerate() {
            factors[i] = if self.bool_chain[..self.nbool_chain].iter().any(|e| e.0 == v) {
                v
            } else if let Some((m, inv)) = self.bool_float(v) {
                if inv {
                    self.int32(Alu::Inot, [m, u, u], at)?
                } else {
                    m
                }
            } else {
                return Err(MaliError::Defect(Defect::IrIndex));
            };
            self.bool_leaves(factors[i], &mut leaves, &mut n)?;
        }
        /* the rounds of [`Fs::mix_product`]: each pairs from the top, the
         * one left over at the bottom joins the next round's bottom */
        let mut len = n;
        while len > 1 {
            let mut next = [u; MAX_BOOL_LEAVES];
            let mut k = 0;
            let mut i = len;
            while i >= 2 {
                /* the later leaf first, unless it is a bool word's `inot`
                 * beside another mask (deqp_fsunif5_nested_fs:
                 * `LSHIFT_AND.i32 r2, r2^, 0x0.b00, r3^` of the bvec4's
                 * words and `u4.w1.not`; [`Fs::mix_product`] the same) */
                let word_not =
                    |f: &Self, m: Val| matches!(f.alu_of(m), Some((Alu::Inot, [w, ..])) if f.alu_of(w).is_none());
                /* (and after a mask of more words, the `inot` of an `ior`
                 * the round before made: deqp_unif2_fs_struct_uniform's
                 * `LSHIFT_AND.i32 r1, r1^, 0x0.b00, r2^` of five words
                 * and `m2[0]`, `m2[1]`'s `inot(ior(..))`) */
                let (a, b) = match (word_not(self, leaves[i - 1]), word_not(self, leaves[i - 2])) {
                    _ if self.inot32(leaves[i - 1]).is_some_and(|o| matches!(self.alu_of(o), Some((Alu::Ior, _))))
                        && self.mask_words(leaves[i - 2]) > self.mask_words(leaves[i - 1]) =>
                    {
                        (leaves[i - 2], leaves[i - 1])
                    }
                    (true, false) => (leaves[i - 2], leaves[i - 1]),
                    _ => (leaves[i - 1], leaves[i - 2]),
                };
                /* two `inot`s are the `inot` of their `ior` (De Morgan,
                 * nir_opt_algebraic.py:1783): every member compared with
                 * `false` (deqp_fsunif6_initial_struct_in_array_fs: one
                 * `LSHIFT_OR.i32` tree of the words, paired as the `iand`s
                 * would be). The operand of more words is first, the later
                 * leaf on a tie (deqp_fsunif6_initial_nested_fs's
                 * `LSHIFT_OR.i32 r1, r1^, 0x0.b00, r2^`: five words, then
                 * two) */
                next[k] = match (self.inot32(leaves[i - 1]), self.inot32(leaves[i - 2])) {
                    (Some(p), Some(q)) => {
                        let (p, q) = if self.mask_words(q) > self.mask_words(p) { (q, p) } else { (p, q) };
                        let o = self.int32(Alu::Ior, [p, q, u], at)?;
                        self.int32(Alu::Inot, [o, u, u], at)?
                    }
                    _ => self.op32(Alu::Iand, [a, b, u], at)?,
                };
                k += 1;
                i -= 2;
            }
            if i == 1 {
                next[k] = leaves[0];
                k += 1;
            }
            /* `next` is top first; the next round reads bottom first */
            for j in 0..k {
                leaves[j] = next[k - 1 - j];
            }
            len = k;
        }
        let mask = leaves[0];
        /* `b2f(inot(m))` is `bcsel(m, 0.0, 1.0)`, the select's arms
         * swapped (deqp_fsunif6_initial_nested_fs: `MUX.v2i16 r0,
         * 0x3C000000.h11, 0x0, r0^.h00`) */
        let r = match self.inot32(mask) {
            Some(m) => self.op32(Alu::Bcsel, [m, Val::Const(0), Val::Const(F32_ONE)], at)?,
            _ => self.op32(Alu::B2f, [mask, u, u], at)?,
        };
        if self.nbool_chain < MAX_CMP_CHAIN && !self.bool_chain[..self.nbool_chain].iter().any(|e| e.0 == r) {
            self.bool_chain[self.nbool_chain] = (r, factors[0], factors[1]);
            self.nbool_chain += 1;
        }
        Ok(r)
    }

    /// The words a 32-bit mask tree reads: an `ior`'s or `iand`'s, its two
    /// sources' summed, an `inot`'s its source's, anything else one
    /// ([`Fs::bool_product`]'s pair order).
    pub(super) fn mask_words(&self, v: Val) -> usize {
        match self.alu_of(v) {
            Some((Alu::Ior | Alu::Iand, [a, b, _])) => self.mask_words(a) + self.mask_words(b),
            Some((Alu::Inot, [a, ..])) => self.mask_words(a),
            _ => 1,
        }
    }

    /// Appends the leaves of `v` in source order to `leaves[..*n]`: an
    /// entry of `bool_chain`'s, its two factors' leaves; any other value, a
    /// leaf. More than [`MAX_BOOL_LEAVES`] is refused. An entry's factors
    /// were made before it, so the walk ends.
    pub(super) fn bool_leaves(
        &self,
        v: Val,
        leaves: &mut [Val; MAX_BOOL_LEAVES],
        n: &mut usize,
    ) -> Result<(), MaliError> {
        if let Some(&(_, a, b)) = self.bool_chain[..self.nbool_chain].iter().find(|e| e.0 == v) {
            self.bool_leaves(a, leaves, n)?;
            return self.bool_leaves(b, leaves, n);
        }
        if *n >= MAX_BOOL_LEAVES {
            return Err(MaliError::ColourForm);
        }
        leaves[*n] = v;
        *n += 1;
        Ok(())
    }

    /// `v` is a 32-bit boolean ([`Fs::mask_lane`]) or the `ior` / `iand`
    /// of two ([`Fs::mask_op`]).
    pub(super) fn bool32(&self, v: Val) -> bool {
        match self.alu_of(v) {
            Some((Alu::Ior | Alu::Iand, [a, b, _])) if !self.mask16(v) => self.bool32(a) && self.bool32(b),
            /* a 16-bit mask widened for a 32-bit `iand` ([`Fs::mask_op`]) */
            Some((Alu::I2i32, [a, ..])) => self.mask16(a),
            _ => self.mask_lane(v) || self.fcmp32(v),
        }
    }

    /// `v` is the 32-bit mask of an fp32 compare of a mediump shader (an
    /// integer's float on one side, the walk's compare arm): a boolean of
    /// its compare's width (`pan_nir_lower_bool_to_bitsize`).
    pub(super) fn fcmp32(&self, v: Val) -> bool {
        matches!(v, Val::Lane(n, 0) if matches!(
            self.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 32, width: 1, .. }
        )) && !self.prec.highp
    }

    /// `v` is the 32-bit mask of an fp32 compare of two varyings' lanes as
    /// loaded (a highp shader's, or the late rule's of [`Fs::varying_cmp16`]).
    pub(super) fn varying_fcmp32(&self, v: Val) -> bool {
        let varying = |x: Val| self.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
        matches!(v, Val::Lane(n, 0) if matches!(
            self.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::Fcmp(_)), bits: 32, width: 1, src: [a, b, _] } if varying(a) && varying(b)
        ))
    }

    /// `iand(p, q)` of two fp32 compares' masks ([`Fs::fcmp32`]) that no
    /// rule of nir_opt_algebraic.py rewrites: the `&&` stays a `iand`,
    /// which `va_fuse_cmp` makes one `FCMP_AND.f32` (deqp_intval_reslib_
    /// int_vs's `float(b) <= atemp && atemp <= float(b + 1)`, `atemp` on
    /// either side). A constant operand (the rules of :918, :1162-1165,
    /// :1206-1214) other than one constant shared in opposite places (no
    /// rule takes it, deqp_intval3_reslib_const_int_vs), an operand shared
    /// in the same place (:1158-1161) or the same compare with its sources
    /// swapped (:749-750) is another program in Mesa, with no reference:
    /// refused.
    pub(super) fn and_fcmp32(&self, p: Val, q: Val) -> bool {
        let (Some((Alu::Fcmp(c), [a, b, _])), Some((Alu::Fcmp(d), [x, y, _]))) = (self.alu_of(p), self.alu_of(q))
        else {
            return false;
        };
        let k = |v: &Val| matches!(v, Val::Const(_));
        /* one constant in each, the same, in opposite places: `c >= x &&
         * y >= c` of the link's constant varying (deqp_intval3_reslib_const_
         * int_vs's `float(b) <= atemp && atemp <= float(b + 1)`, `atemp`
         * folded to 123.5: `FCMP_OR.f32.ge.m1 r1, r1^, u2.w1, 0x0`, then
         * `FCMP_AND.f32.ge.m1 r0, u2.w1, r0^, r1^`) */
        let crossed = (k(&a) && !k(&b) && k(&y) && !k(&x) && a == y) || (k(&b) && !k(&a) && k(&x) && !k(&y) && b == x);
        self.fcmp32(p)
            && self.fcmp32(q)
            && (crossed || ![a, b, x, y].iter().any(k))
            && a != x
            && b != y
            && !(c == d && a == y && b == x)
    }

    /// `v` is a mediump fp16 compare of two varyings' lanes (`sc.x <
    /// sc.z`): Some(its condition and operands). Mesa's late rule
    /// `flt(f2fmp(a), f2fmp(b))` -> `flt(a, b)` (nir_opt_algebraic.py:
    /// 4185-4186) takes it back to the fp32 words, its mask 32-bit.
    pub(super) fn varying_cmp16(&self, v: Val) -> Option<(Cmpf, Val, Val)> {
        let varying = |x: Val| self.input_lane(x).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
        match (v, self.alu_of(v)) {
            (Val::Lane(n, 0), Some((Alu::Fcmp(c), [a, b, _])))
                if self.nir.nodes[n as usize].bits == 16 && varying(a) && varying(b) =>
            {
                Some((c, a, b))
            }
            _ => None,
        }
    }

    /// `p && q` of two mediump compares (BOOL_AND: glmark2 shadow fs
    /// cf4b's `ShadowCoord.w > 0.0 && dist < ShadowCoord.z`;
    /// docs/notes/mali-bool-and.md). A compare of two varyings' lanes is
    /// fp32 in Mesa ([`Fs::varying_cmp16`]), and
    /// `pan_nir_lower_bool_to_bitsize` gives the `iand` its first
    /// source's width: a 16-bit `iand` reading the 32-bit mask's low half
    /// (gm2_nbshrf_1: `FCMP_OR.f32.lt.m1 r0, r0^, r2^, 0x0`, `FCMP_OR.v2f16
    /// .lt.m1 r1, 0x0, r1^.h00, 0x0`, `LSHIFT_AND.v2i16 r0, r1^.h00,
    /// 0x0.b00, r0^`), or of two 16-bit masks (gm2_nbshrf_2). The first
    /// compare's being fp32 makes a 32-bit `iand`, and two compares that
    /// share an operand in the same place are nir_opt_algebraic.py:1158-
    /// 1165's `fmin` / `fmax` ([`Fs::and_masks`]: the constant second, or
    /// the first operand shared); two `==` / `!=` have no rule (a plain
    /// `iand`); the other forms no reference draws, refused.
    pub(super) fn and16(&mut self, p: Val, q: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        if self.varying_cmp16(p).is_some() {
            return Err(MaliError::IntValue);
        }
        if let (Some((Alu::Fcmp(c), [a, b, _])), Some((Alu::Fcmp(d), [x, y, _]))) = (self.alu_of(p), self.alu_of(q)) {
            if self.varying_cmp16(q).is_none() && (a == x || b == y) {
                match (c, d, b, y) {
                    (Cmpf::Lt, Cmpf::Lt, Val::Const(_), _) if b == y => return self.and_masks(p, q, at),
                    /* `flt(a, b) && flt(a, c)`, `b` and `c` not
                     * constants: `flt(a, fmin(b, c))` (:1157,
                     * [`Fs::and_masks`]; deqp_intval3_opfs_logical_and_bool,
                     * plan #367 INT_VALUE ideas) */
                    (Cmpf::Lt, Cmpf::Lt, _, _)
                        if a == x && !matches!(b, Val::Const(_)) && !matches!(y, Val::Const(_)) =>
                    {
                        return self.and_masks(p, q, at)
                    }
                    /* two `feq` / `fneu` both read again have no rule: the
                     * 16-bit `iand` stays, as in Mesa (ideas c565 and
                     * 1aca's `v1.w == 0.0 && v2.w == 0.0`; gm2_ideas_2:
                     * `LSHIFT_AND.v2i16 r4, r7^.h00, 0x0.b00, r4^` of two
                     * `FCMP_OR.v2f16.eq.m1`). A `feq` read once is :1213's
                     * `feq(fadd(fabs(a), fabs(b)), 0.0)`; the readers are
                     * known only at selection, which refuses it there
                     * (`lane_tree.rs` `and_cmp`) */
                    (Cmpf::Eq, Cmpf::Eq, ..) | (Cmpf::Ne, Cmpf::Ne, ..) => {}
                    _ => return Err(MaliError::IntValue),
                }
            }
        }
        /* the late rule rewrites the compare where it stands: the 16-bit
         * node becomes the fp32 one when nothing reads it yet, so neither
         * lane is narrowed for it ([`convert_inputs16`] pairs `w` alone,
         * `FADD.f32.discard r1.h0, r3^, 0x0.neg`) */
        if let (Some(_), Val::Lane(n, 0)) = (self.varying_cmp16(q), q) {
            let read = self.nir.nodes[..self.nir.n].iter().any(|nd| nd.src.contains(&q));
            if read {
                return Err(MaliError::IntValue);
            }
            self.nir.nodes[n as usize].bits = 32;
        }
        if !matches!(self.alu_of(p), Some((Alu::Fcmp(_), _))) || !matches!(self.alu_of(q), Some((Alu::Fcmp(_), _))) {
            return Err(MaliError::IntValue);
        }
        self.node(Alu::Iand, [p, q, u], at)
    }

    /// `op` (`ior`, `iand`) of two booleans of `any` / `all`: two constants
    /// folded, two 32-bit masks a 32-bit node, two 16-bit masks a 16-bit
    /// one (`pan_nir_lower_bool_to_bitsize` gives a bool its compare's
    /// width). Another mix has no reference.
    pub(super) fn mask_op(&mut self, op: Alu, a: Val, b: Val, at: usize) -> Result<Val, MaliError> {
        let u = Val::Undef;
        match (a, b) {
            (Val::Const(x), Val::Const(y)) => Ok(Val::Const(if op == Alu::Ior { x | y } else { x & y })),
            /* a lane the constants decided beside run-time lanes (an
             * `ivec == ivec` with a constant lane on both sides): `ior(a,
             * true)` is true, `ior(a, false)` `a`, `iand(a, false)` false,
             * `iand(a, true)` `a` (nir_opt_algebraic.py), so the reduction
             * keeps the run-time lanes' compares alone or is a constant,
             * whose `if` `nir_opt_dead_cf` removes ([`walk_nodes`]). Not
             * where the constant takes a compare of a varying's lane away:
             * the link kept that lane and Mesa's load stays as wide
             * (random.comparison_ops.fragment.27's `.v3` load of which one
             * lane is read), which the layout does not draw. Where every
             * varying lane the compare reads is read by another live
             * instruction of the module too ([`lanes_read_twice`]), the
             * load stays as wide without it and the lane folds as Mesa's
             * does (basic_shader.91's `vec4(c, o, c, n) == vec4(m, l, a,
             * k)`, `c` read again by `int(c)`: deqp_c1_fcmpdead_bs91).
             * Also dEQP's random vectors of constants and varyings,
             * `vec4(c, 1.0, c, 7.0) == vec4(b, 1.0, float(a), 7.0)`
             * (deqp_intvalue2_ivb8, tests/mali_intvalue2.rs) */
            (Val::Const(k @ (0 | u32::MAX)), v) | (v, Val::Const(k @ (0 | u32::MAX)))
                if (self.bool32(v) || self.mask16(v))
                    && ((k == 0) == (op == Alu::Ior) || !self.reads_input(v, 0) || self.inputs_read_twice(v, 0)) =>
            {
                Ok(if (k == 0) == (op == Alu::Ior) { v } else { Val::Const(k) })
            }
            /* `iand(inot(a), inot(b))` is `inot(ior(a, b))`
             * (nir_opt_algebraic.py, De Morgan): deqp_fsunif_arr_bvec4's
             * `u_var[0] == bvec4(true, true, false, false)`, its two false
             * lanes `LSHIFT_OR.i32 r1, u2.w1, r1^.b00, u2.w0` then `.not` */
            _ if op == Alu::Iand
                && self.bool32(a)
                && self.bool32(b)
                && self.inot32(a).zip(self.inot32(b)).is_some() =>
            {
                let (Some(p), Some(q)) = (self.inot32(a), self.inot32(b)) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let o = self.int32(Alu::Ior, [p, q, u], at)?;
                self.int32(Alu::Inot, [o, u, u], at)
            }
            /* `iand(ieq(a, 0), ieq(b, 0))` is `ieq(umax(a, b), 0)`
             * (nir_opt_algebraic.py:1383): an `ivec == ivec(0)` of dEQP's
             * uniform check, `CSEL.u32.gt r1, u3.w1, u3.w0, u3.w1, u3.w0`
             * a lane and one `ICMP_OR.u32.eq.m1 r1, r1^, 0x0, 0x0`
             * (deqp_fcf2c_random_42) */
            _ if op == Alu::Iand && self.zero_compare(a).zip(self.zero_compare(b)).is_some() => {
                let (Some(p), Some(q)) = (self.zero_compare(a), self.zero_compare(b)) else {
                    return Err(MaliError::Defect(Defect::IrIndex));
                };
                let m = self.int32(Alu::Umax, [p, q, u], at)?;
                self.int32(Alu::Icmp(Cmpf::Eq), [m, Val::Const(0), u], at)
            }
            _ if self.bool32(a) && self.bool32(b) => self.int32(op, [a, b, u], at),
            _ if self.mask16(a) && self.mask16(b) => self.node(op, [a, b, u], at),
            /* a 32-bit mask, then a 16-bit one: the 16-bit one's `i2i32`
             * (`pan_nir_lower_bool_to_bitsize` gives the `iand` its first
             * source's width; a 16-bit mask first is another program, with
             * no reference here), then the 32-bit node (deqp_fsint_conv_vec2_
             * ivec2_to_bvec4's `bvec4(in0, in1) == ref_out0`: `ICMP_OR.v2u16
             * .eq.m1 r2, r0.h11, u2.w1.h00, 0x0`, `S16_TO_S32 r2, r2^.h0`,
             * `LSHIFT_AND.i32 r1, r1^, 0x0.b00, r2^`) */
            /* (so when the fp16 compares read two or more loads, dEQP's
             * scalar varyings: the link packs their lanes into one load,
             * which [`convert_inputs16`] converts by pairs of the slot and
             * [`select_highp`] pairs after the link's move of the compares,
             * lanes swapped where their users come so, [`beside16`];
             * deqp_fsint_conv_bool_float_int_to_bvec3's `FCMP_OR.v2f16.ne.m1
             * r0, r0^.h10, 0x0, 0x0`, deqp_fsint3_vc_bfiv2_bvec4) */
            _ if self.bool32(a) && self.mask16(b) => {
                let w = self.int32(Alu::I2i32, [b, u, u], at)?;
                self.int32(op, [a, w, u], at)
            }
            /* a 16-bit mask with a 32-bit compare of two ints: a 16-bit
             * node, the 16-bit mask first (deqp_intval5_mask1632's `(v.x >
             * 0.0) && (i < 1)`: `LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00, r1^`),
             * or with another 32-bit mask (the equality of an int's boolean
             * and a bool word: deqp_fsintres_vcomb_int_bool_bvec2's
             * `bvec2(int, bool) == ref`, `ICMP_OR.u32.eq.m1 r1, r1^, u2.w0`
             * then `LSHIFT_AND.v2i16 r0, r0^.h00, 0x0.b00, r1^`): the
             * `i2i16` `make_sources_canonical` puts before the operation is
             * no instruction, but it keeps the compare in place
             * ([`nir::move_compares_late`]). A 32-bit mask first is the
             * `i2i32` arm above (deqp_fsint_conv_vec2_ivec2_to_bvec4) */
            _ if op == Alu::Iand && self.mask16(a) && (self.int_compare(b) || self.bool32(b)) => {
                self.node(op, [a, b, u], at)
            }
            _ => Err(MaliError::IntValue),
        }
    }

    /// `v`'s tree reads a varying's lane ([`Fs::mask_op`]).
    fn reads_input(&self, v: Val, depth: u8) -> bool {
        let Val::Lane(n, _) = v else { return false };
        let nd = self.nir.nodes[n as usize];
        match nd.kind {
            Kind::Input { .. } => true,
            Kind::Alu(a) => depth >= 16 || nd.src[..a.arity()].iter().any(|&x| self.reads_input(x, depth + 1)),
            _ => false,
        }
    }

    /// Every varying lane `v`'s tree reads is one of
    /// [`Fs::lanes_read_twice`] ([`Fs::mask_op`]).
    fn inputs_read_twice(&self, v: Val, depth: u8) -> bool {
        let Val::Lane(n, c) = v else { return true };
        let nd = self.nir.nodes[n as usize];
        match nd.kind {
            Kind::Input { loc, .. } => {
                loc < 32 && self.lanes_read_twice >> (4 * u32::from(loc) + u32::from(c & 3)) & 1 != 0
            }
            Kind::Alu(a) => depth < 16 && nd.src[..a.arity()].iter().all(|&x| self.inputs_read_twice(x, depth + 1)),
            _ => true,
        }
    }

    /// The `a` of `v`, a 32-bit `ieq(a, 0)`.
    pub(super) fn zero_compare(&self, v: Val) -> Option<Val> {
        let Val::Lane(n, 0) = v else { return None };
        match self.nir.nodes[n as usize] {
            NirNode { kind: Kind::Alu(Alu::Icmp(Cmpf::Eq)), bits: 32, width: 1, src: [a, Val::Const(0), _] } => Some(a),
            _ => None,
        }
    }

    /// `v` is a lane of a varying load of which a 16-bit compare reads
    /// another lane (dEQP's `bvec4(v_in0)`).
    pub(super) fn cmp16_other_lane(&self, v: Val) -> bool {
        let Val::Lane(n, c) = v else { return false };
        if !matches!(self.nir.nodes[n as usize].kind, Kind::Input { loc, .. } if (loc as usize) < MAX_VARYINGS) {
            return false;
        }
        self.nir.nodes[..self.nir.n].iter().any(|nd| {
            matches!(nd.kind, Kind::Alu(Alu::Fcmp(_)))
                && nd.bits == 16
                && nd.src[..2].iter().any(|s| matches!(*s, Val::Lane(m, d) if m == n && d != c))
        })
    }

    /// `v` is a mediump shader's 32-bit compare of two integers, neither a
    /// boolean ([`Fs::mask_lane`]; a constant counts as an integer).
    pub(super) fn int_compare(&self, v: Val) -> bool {
        let int = |x: Val| matches!(x, Val::Const(_)) || !self.mask_lane(x);
        matches!(v, Val::Lane(n, 0) if self.nir.nodes[n as usize].bits == 32)
            && matches!(self.alu_of(v), Some((Alu::Icmp(_), [x, y, _])) if int(x) && int(y))
            && !self.prec.highp
    }

    /// `v` is the 32-bit `inot` of a boolean: Some(the boolean).
    pub(super) fn inot32(&self, v: Val) -> Option<Val> {
        match (v, self.alu_of(v)) {
            (Val::Lane(n, _), Some((Alu::Inot, [b, ..])))
                if self.nir.nodes[n as usize].bits == 32 && self.bool32(b) =>
            {
                Some(b)
            }
            _ => None,
        }
    }
}

/// The varying lanes (bit `4 * loc + component`, `loc` below 32) that two
/// or more live instructions of module `m` read ([`Fs::mask_op`]): a lane
/// a folded compare no longer reads is still loaded for the other.
pub(super) fn lanes_read_twice(m: &Module<'_>, live: &[bool]) -> u128 {
    let n = m.instrs.len().min(MAX_VALUES);
    let (mut once, mut twice) = (0u128, 0u128);
    for (i, op) in m.instrs[..n].iter().enumerate() {
        if !live.get(i).copied().unwrap_or(true) {
            continue;
        }
        let mut mine = 0u128;
        op.for_each_src(|s| {
            if let Some(&ir::Op::LoadInput { slot: IoSlot::Varying(loc), comps }) = m.instrs.get(s.val.0 as usize) {
                if loc < 32 {
                    for &c in &s.swizzle {
                        mine |= 1 << (4 * u32::from(loc) + u32::from(c.min(comps.max(1) - 1) & 3));
                    }
                }
            }
        });
        twice |= once & mine;
        once |= mine;
    }
    twice
}
