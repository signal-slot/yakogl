// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The order of a load's conversions ([`conversion_order`]) and the tree
//! predicates it reads.

use super::*;

/// Lane `lane` of IR value `v`, read before instruction `at`, is a constant
/// expression of GLSL (a literal, a `const` variable, an operation on
/// those), which Mesa's AST-to-HIR folds and a vector constructor packs
/// with its other constant arguments into one `ir_constant`
/// (ast_function.cpp `emit_inline_vector_constructor`): `Some(true)`. A
/// value that is constant only after NIR's folds (a variable that is not
/// `const`, initialised with a constant) is `Some(false)`, as is every
/// other value. `None` where the IR does not tell: the front end's class of
/// a float variable says it (precision.rs: a `const` that folds has no
/// precision of its own and is stored at full width, [`Prec::High`]; a
/// variable of a mediump shader is [`Prec::Medium`]), an int variable has
/// no class.
pub(super) fn glsl_constant(m: &Module<'_>, v: ir::ValueId, lane: usize, at: usize, depth: u8) -> Option<bool> {
    if depth > 8 {
        return None;
    }
    match *m.def(v)? {
        ir::Op::ConstF32(_) | ir::Op::ConstI32(_) | ir::Op::ConstBool(_) => Some(true),
        ir::Op::Alu(op, s) => {
            let mut all = Some(true);
            for x in &s[..ir_arity(op)] {
                match glsl_constant(m, x.val, x.swizzle[lane] as usize & 3, at, depth + 1) {
                    Some(true) => {}
                    Some(false) => return Some(false),
                    None => all = None,
                }
            }
            all
        }
        ir::Op::LoadLocal { local, index: None, .. } => {
            let decl = m.locals.get(local.0 as usize)?;
            if decl.name.is_empty() {
                /* a constructor's temporary: the store of this lane */
                let stores = m.instrs[..at.min(v.0 as usize)].iter().rev();
                for o in stores {
                    if let ir::Op::StoreLocal { local: l, index: None, src, write_mask } = *o {
                        if l == local && write_mask >> lane & 1 != 0 {
                            return glsl_constant(m, src.val, src.swizzle[lane] as usize & 3, at, depth + 1);
                        }
                    }
                }
                return None;
            }
            match (decl.ty.scalar, m.local_prec_of(local)) {
                (ir::ScalarType::F32, ir::Prec::Medium) => Some(false),
                (ir::ScalarType::F32, ir::Prec::High) => Some(true),
                _ => None,
            }
        }
        ir::Op::LoadLocal { .. } => None,
        _ => Some(false),
    }
}

/// Lanes `a` and `b` are a word of the colour (x,y or z,w), not an
/// operation's operand.
pub(super) fn colour_word(f: &Fs<'_>, a: Val, b: Val) -> bool {
    f.colour.is_some_and(|c| (a, b) == (c[0], c[1]) || (a, b) == (c[2], c[3]))
}

/// Computed lane `v` is one [`vectorise`] takes second in a word after a
/// constant ([`Leaf::Lane`], the constant first): a sum, a product or an
/// `ffma`, whose lane [`lane_tree`] makes a half of its pair's operation or
/// an operation of its own as `nir_opt_vectorize` does ([`Fs::pair_lane`],
/// [`split_sum`], [`split_product`]), or a `min` or `max` of lanes that are
/// not computed ([`mates`]). So is a lane of the operator suite's one-lane
/// built-ins (F-KBUILTIN: `abs`, `ceil`, `floor`, `exp2`, `sqrt`'s `frcp`,
/// `inversesqrt`; deqp_c1_fkbuiltin_abs_mediump_vec2's `FADD.v2f16 r1,
/// r1^.abs.h00, 0x0.neg`, then `MKVEC.v2i16 r1, 0x0.h0, r1^.h0`), of a
/// `clamp` whose lanes Mesa keeps apart ([`clamp_paired`]) and of a highp
/// `step`'s fp32 compare (deqp_vrinflow_step_vec2's `FCMP_OR.f32.ge.m1`,
/// `MUX.v2i16` per lane). A mediump `step` (deqp_intval3_opfs_step_float_vec2_mediump,
/// which Mesa makes one `FCMP_OR.v2f16.ge.f1 r0, r1^.h10, r0^.h00`) has no
/// arm that pairs it: refused. `clamp(vec2, float, float)`'s one
/// `FMIN.v2f16` is [`vectorise`]'s.
pub(super) fn const_then_lane(f: &Fs<'_>, v: Val) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fadd | Alu::Fmul | Alu::Ffma, _)) => true,
        Some((Alu::Fmin, _)) if clamp_paired(f, v) == Some(false) => true,
        Some((Alu::Fmin | Alu::Fmax, s)) => s[..2].iter().all(|&x| f.alu_of(x).is_none()),
        Some((Alu::Fabs | Alu::Fceil | Alu::Ffloor | Alu::Fexp2 | Alu::Frcp | Alu::Frsq, _)) => true,
        Some((Alu::B2f, [m, ..])) => {
            matches!(f.alu_of(m), Some((Alu::Fcmp(_), [x, y, _])) if f.hp_lane(x) && f.hp_lane(y))
        }
        _ if raw_transc(f, v) => true,
        _ if super::ffwd_pow::ffwd_lane(f, v) => true,
        _ => false,
    }
}

/// Lane `v` is `clamp(x, lo, hi)` of loads' lanes (`fmin(fmax(x, lo),
/// hi)`): whether its upper bound pairs with another lane's of the same
/// clamp. When none does, Mesa keeps each lane its own `FMAX.v2f16` and
/// `FMIN.v2f16` on `.h00` (deqp_c1_fkbuiltin_clamp_mediump_vec2's `clamp(in0, in1, in2)` of
/// vec2s; the `fmax`es split as `in0.wy` pairs no way). An upper bound
/// shared by both lanes (`clamp(vec2, float, float)`,
/// deqp_highpfs_pt_clamp_vec2_float_float's one `FMIN.v2f16 r0, r0^,
/// r1^.h00` over the `MKVEC.v2i16` of the two `FMAX`) or an aligned pair
/// of one varying's components makes the `fmin`s one operation of two
/// lanes ([`clamp_paired`] `Some(true)`, [`vectorise`]'s half of it).
pub(super) fn clamp_paired(f: &Fs<'_>, v: Val) -> Option<bool> {
    let Val::Lane(n, _) = v else { return None };
    let Some((Alu::Fmin, [m, hi, _])) = f.alu_of(v) else { return None };
    let Some((Alu::Fmax, [x, lo, _])) = f.alu_of(m) else { return None };
    if [x, lo, hi].iter().any(|&s| f.alu_of(s).is_some()) {
        return None;
    }
    let pairs = |a: Val, b: Val| {
        a == b
            || match (f.input_lane(a), f.input_lane(b)) {
                (Some((v, i)), Some((w, j))) => v == w && i / 2 == j / 2,
                _ => false,
            }
    };
    let at = f.origin[n as usize];
    Some((0..f.nir.n).any(|k| {
        k != n as usize
            && f.origin[k] == at
            && match f.alu_of(Val::Lane(k as _, 0)) {
                Some((Alu::Fmin, [_, h2, _])) => pairs(hi, h2),
                _ => false,
            }
    }))
}

/// Varying location `v` keeps every declared component, in consecutive
/// scalar slots from the middle of a slot that another varying's lanes
/// start: a vector the link packed behind another whole (gm2_vload_6's
/// v_v), not one whose lanes the link dropped or merged.
pub(super) fn packed_whole(f: &Fs<'_>, v: u8) -> bool {
    let Some((lanes, &n)) = f.lane_of.get(v as usize).zip(f.var_comps.get(v as usize)) else {
        return false;
    };
    let at = |c: usize| lanes.get(c).copied().flatten().map(|(s, l)| 4 * u32::from(s) + u32::from(l));
    let Some(first) = at(0) else { return false };
    let consecutive = (0..n as usize).all(|c| at(c) == Some(first + c as u32));
    let slot = (first / 4) as u8;
    let in_slot = |l: usize| l != v as usize && f.lane_of[l].iter().flatten().any(|&(s, _)| s == slot);
    /* each varying beside it in the slot whole too: every declared lane
     * kept and read (gm2_faupage_2's vec4s, a lane of which the link
     * drops, have no reference here) */
    let whole = |l: usize| {
        let n = f.var_comps[l].min(4) as usize;
        n > 0 && f.lane_of[l][..n].iter().all(Option::is_some)
    };
    let beside = (0..MAX_VARYINGS).any(in_slot) && (0..MAX_VARYINGS).filter(|&l| in_slot(l)).all(whole);
    consecutive && first % 4 != 0 && beside
}

/// Where the loads' fp16 conversions stand, in Mesa's order
/// ([`Conversions`]): an aligned pair that [`Leaf::Half`] reads is one
/// conversion (`V2F32_TO_V2F16`, the even lane low), and so is an aligned
/// pair of the colour's own lanes that no tree reads, whatever leaves read
/// them (deqp_mixprec_rot3's `(w, x, y, 1.0)`: w alone, then (x, y);
/// fsload_mk_pair's (z, w) beside constants); every other lane is alone
/// (`FADD.f32 .h0`). Mesa converts the lanes its fp16 trees read
/// where the varying's `f2fmp` stands, in lane order (`nir_lower_alu_width`
/// splits the vector conversion): at the load here. The colour's own lanes
/// lose their conversion at the link (`f2f32(f2fmp(a))` is `a`,
/// nir_opt_algebraic.py:1991, the colour being stored at fp32 then), and
/// `nir_lower_mediump_io` converts the stored colour right before its
/// store (bifrost_nir.c:914, nir_lower_mediump.c:102-104): after
/// everything else, a discard included, in the colour's lane order across
/// the loads (fsconv_cpq, fsconv_discw). `nir_opt_vectorize` makes the two
/// lanes of an aligned pair of one load one conversion at the first one's
/// place, that lane low (nir_opt_vectorize.c:166-171 and 559;
/// intloop_ifloop.expect.json's `(v.z, v.w, v.x, 1.0)`: the pair z,w
/// first, then x). A pair Mesa makes with its odd lane low is one
/// conversion, the even lane the high half, when both lanes are lone colour
/// lanes (deqp_varyload_rnd31) or the odd one is a tree's read first and
/// the even one a lone colour lane (fsload_disc_col: the compare's y, then
/// the colour's x; deqp_varyload2_rnd46); any other pair with its odd lane
/// low (swap_yx's `V2F32_TO_V2F16 r0, r1^, r0^`), or a load whose fp16
/// trees read lanes of two varyings (each its own `f2fmp`, at its own
/// place), has no reference here.
pub(super) fn conversion_order(
    f: &Fs<'_>,
    pr: &Pairs,
    roots: [PairId; 2],
    coord_load: Option<u8>,
    conv_form: &mut [[Option<bool>; 4]; MAX_VARYINGS],
) -> Result<Conversions, MaliError> {
    let mut out = Conversions {
        at_load: [[NO_LANE; 4]; MAX_VARYINGS],
        lazy: [false; MAX_VARYINGS],
        swap: [0; MAX_VARYINGS],
        at_store: [(0, NO_LANE); 8],
        n: 0,
        later: [(0, 0, NO_LANE); 8],
        n_later: 0,
    };
    let lanes_of = leaf_lanes;
    /* the lanes the fp16 trees convert: every leaf but the colour's own,
     * and the lanes an operation read that the walk folded ([`Fs::folded`]) */
    let mut tree = [0u8; MAX_VARYINGS];
    let wide = wide_colour_lanes(pr, roots);
    for (i, x) in pr.nodes[..pr.n].iter().enumerate() {
        if roots.contains(&PairId::new(i)) || wide.contains(&Some(PairId::new(i))) {
            continue;
        }
        /* a constant then a lane as an operation's operand is its tree's
         * lane, converted at the load (deqp_colourpair_rnd_fs_ck_product's
         * `FADD.f32 r0.h0` of `d`, read by both `MKVEC`s) */
        for (k, c) in lanes_of(x).into_iter().flatten() {
            tree[k as usize] |= 1 << c;
        }
    }
    for (loc, &m) in f.folded.iter().enumerate() {
        for c in (0..4u8).filter(|&c| m & 1 << c != 0) {
            if let Some((slot, lane)) = f.lane_of[loc][c as usize] {
                if let Some(k) = f.varyings[..f.nvar].iter().position(|v| v.location == slot) {
                    tree[k] |= 1 << lane;
                }
            }
        }
    }
    for k in 0..f.nvar {
        let slot = f.varyings[k].location;
        /* the varyings whose lanes the trees convert here (a matrix's
         * columns are one variable, one `f2fmp` of the packed slots:
         * deqp_constop_matrix_preinc_mediump_mat3_fs's `f2f16 %2.zw` of
         * column 0's z and column 1's x) */
        let mut bases = 0u32;
        let mut vectors = true;
        for l in (0..MAX_VARYINGS)
            .filter(|&l| f.lane_of[l].iter().flatten().any(|&(s, lane)| s == slot && tree[k] & 1 << lane != 0))
        {
            /* (and a varying array's elements are one variable, one
             * `f2fmp` of the packed lanes: deqp_mixprec3_vary_array_static's
             * two `V2F32_TO_V2F16` of `var[0..3]` in one slot) */
            let mut base = f.mat_base(l as u8);
            while base > 0 && base < 32 && f.arr_el >> base & 1 != 0 {
                base -= 1;
            }
            bases |= 1u32.checked_shl(u32::from(base)).unwrap_or(0);
            out.lazy[k] |= (f.arr_el >> l & 1 != 0 || f.arr_el.checked_shr(l as u32 + 1).is_some_and(|x| x & 1 != 0))
                && !element_alone(f, l, slot);
            /* a mediump float vec3 or vec4 of its own, not a matrix
             * column */
            vectors &= f.var_comps[l] >= 3
                && f.mat_col & (1 << (l & 31)) == 0
                && f.mat_col & (1 << ((l + 1) & 31)) == 0
                && f.prec.other >> (base & 31) & 1 == 0;
        }
        /* two or more such vectors the link packed into one slot are each
         * its own `f2fmp`, whose lanes `nir_opt_vectorize` pairs on the
         * load they share, in lane order whatever variable each lane is
         * (gm2_vload_1: `V2F32_TO_V2F16 r1, r2^, r3^` of (v_n.z, v_e.x),
         * then `MKVEC.v2i16 r3, r1.h1, r2.h0` for v_e.xy;
         * docs/notes/mali-varying-load.md): each at its variable's first
         * read ([`Conversions::later`], below). Any other slot of several
         * variables: each its own `f2fmp` where it is first read,
         * `nir_opt_vectorize` making the two of an aligned pair one at the
         * first one's place, the even lane low (deqp_varyload_basic33: `a`,
         * `b` packed as x, y, read by one fp16 vector, `V2F32_TO_V2F16 r0,
         * r0^, r1^` before the `FMA.v2f16`): the conversions at their first
         * reader ([`Conversions::lazy`]), Mesa's order checked below.
         * Packed vectors in a highp or mixed-precision shader
         * (gm2_cf_loop1_if_fs's `highp vec3 lv` beside two packed mediump
         * vec3s) have no reference */
        if bases.count_ones() > 1 && vectors && (f.prec.highp || f.mixed) {
            return Err(MaliError::FsVaryingLoad);
        }
        /* (a slot with a matrix varying's lanes is converted at its load,
         * where `main` starts, the even lane low whichever variable is
         * read first: deqp_fcr4_vec3_mat3_mul_mp's third slot, the last
         * column's z and `v_coords`, `V2F32_TO_V2F16 r4, r4^, r5^` and
         * `V2F32_TO_V2F16 r5, r6^, r7^` right after its load) */
        if bases.count_ones() > 1 && !vectors && !matrix_slot(f, slot) {
            out.lazy[k] = true;
        }
        /* Mesa's order of the conversions */
        let mut order = [0u8; 4];
        let mut n = 0;
        let mut push = |c: u8, order: &mut [u8; 4]| {
            if !order[..n].contains(&c) && n < 4 {
                order[n] = c;
                n += 1;
            }
        };
        /* the first read of the variable a lane of this load is (a
         * matrix's columns are one variable: its first column's) */
        let owner_key = |c: u8| -> u32 {
            let Some(l) =
                (0..MAX_VARYINGS).find(|&l| f.lane_of[l].iter().flatten().any(|&(s, lane)| s == slot && lane == c))
            else {
                return 0;
            };
            let base = f.mat_base(l as u8);
            (0..MAX_VARYINGS).filter(|&x| f.mat_base(x as u8) == base).map(|x| f.var_key[x]).min().unwrap_or(0)
        };
        /* a slot of several variables, each its own `f2fmp` where it is
         * first read ([`Conversions::lazy`]): two float varyings of one
         * aligned pair that a `vec2` with a uniform's half reads odd lane
         * first are one conversion with that lane low
         * (deqp_fsunires_rsg_expr12's `vec4(float(e), c, ..) * vec4(c, b,
         * ..)` of `b`, `c` packed as x, y: `f2f16 %2.yx`, `V2F32_TO_V2F16
         * r0, r1^, r0^`, then `MKVEC.v2i16 r1, u2.w0.h0, r0.h0` and
         * `FMA.v2f16 r0, r1^, r0^, 0x0.neg`) */
        let half_lane = pr.half_lane[..pr.n].iter().any(|&h| h);
        let live_key = |c: u8| -> u32 {
            (0..MAX_VARYINGS)
                .find(|&l| f.lane_of[l].iter().flatten().any(|&(s, lane)| s == slot && lane == c))
                .map_or(u32::MAX, |l| f.var_live_key[l])
        };
        /* and so is any aligned pair of two variables that [`convert`]
         * makes one conversion, when the fp16 trees read the odd lane's
         * variable first: each variable's `f2fmp` stands at its first
         * live read and `nir_opt_vectorize` keeps the first one's lane
         * low (deqp_varyres_rnd_cmp6's `d - vec4(c, b, a, 1.5)` of `b`,
         * `c` packed as x, y: `V2F32_TO_V2F16 r0, r1^, r0^`, then
         * `FADD.v2f16 r0, r1^, r0^.neg` with no swizzle;
         * deqp_varyres_rnd_basic71, _sconv6, _sconv65). Lanes converted
         * alone stay alone (deqp_varyres_rnd_cmp15) */
        let form0 = conv_form[k];
        let paired = |c: u8| half_lane || form0[c as usize] == Some(true);
        let odd_first =
            |c: u8| out.lazy[k] && c & 1 == 0 && paired(c) && tree[k] >> c & 3 == 3 && live_key(c + 1) < live_key(c);
        for c in (0..4).filter(|&c| tree[k] & 1 << c != 0) {
            if odd_first(c) {
                push(c + 1, &mut order);
            }
            push(c, &mut order);
        }
        for r in colour_leaves(roots, wide) {
            for (j, c) in lanes_of(&pr.nodes[r.ix()]).into_iter().flatten() {
                if j as usize == k {
                    push(c, &mut order);
                }
            }
        }
        /* its instructions: (first lane, second lane of a pair) */
        let mut mesa = [(0u8, None::<u8>); 4];
        let mut nm = 0;
        for &c in &order[..n] {
            match mesa[..nm].iter_mut().find(|g| g.0 == c ^ 1 && g.1.is_none()) {
                Some(g) => g.1 = Some(c),
                None => {
                    mesa[nm] = (c, None);
                    nm += 1;
                }
            }
        }
        /* [`convert`]'s */
        let mut ours = [(0u8, None::<u8>); 4];
        let mut no = 0;
        let mut c = 0u8;
        while c < 4 {
            match conv_form[k][c as usize] {
                Some(true) => {
                    ours[no] = (c, Some(c + 1));
                    no += 1;
                    c += 2;
                }
                Some(false) => {
                    ours[no] = (c, None);
                    no += 1;
                    c += 1;
                }
                None => c += 1,
            }
        }
        /* an aligned pair of the colour's own lanes, each a lane alone in its
         * leaf, is one conversion, the even lane low, the odd one read as its
         * high half (deqp_mixprec_rot3's `V2F32_TO_V2F16` of (x, y) for
         * `(w, x, y, 1.0)`, then `MKVEC r0.h1, 1.0h`): a pair whose first
         * lane is odd or that a tree reads stays refused below */
        for g in &mesa[..nm] {
            let (c, Some(d)) = (g.0, g.1) else { continue };
            let lone = |c: u8| conv_form[k][c as usize] == Some(false);
            if c & 1 == 0 && lone(c) && lone(d) {
                conv_form[k][c as usize] = Some(true);
                conv_form[k][d as usize] = Some(true);
                let i = ours[..no].iter().position(|o| o.0 == c).ok_or(MaliError::Defect(Defect::IrIndex))?;
                ours[i] = (c, Some(d));
                let j = ours[..no].iter().position(|o| o.0 == d).ok_or(MaliError::Defect(Defect::IrIndex))?;
                ours.copy_within(j + 1..no, j);
                no -= 1;
            }
        }
        /* a pair Mesa makes with its odd lane low, each lane a lone colour
         * lane its leaves read alone (no [`Leaf::Half`] or [`Leaf::Lanes`]
         * of the load): one conversion, the even lane the high half
         * (deqp_varyload_rnd31's `vec4(b, 1.0, a, a)` of `a`, `b` packed
         * as x, y: `V2F32_TO_V2F16 r0, r1^, r0^`, then `MKVEC.v2i16 r1,
         * r0.h0, u2.w0.h0` and `IADD.v2u16 r2, r0^.h11, 0x0`) */
        let halves = pr.nodes[..pr.n].iter().any(|x| {
            /* (the word of two columns' first lanes is no such leaf: each
             * of its lanes is the lone even lane of a pair whose odd lane
             * the sum reads first, [`column_firsts`]) */
            !matches!(*x, P::Leaf(Leaf::Lanes { k: j, c, e, d }) if j == e && column_firsts(f) == Some((j, c, d)))
                && (matches!(*x, P::Leaf(Leaf::Half { k: j, .. } | Leaf::Lanes { k: j, .. }) if j as usize == k)
                    || matches!(*x, P::Leaf(Leaf::Lanes { e, .. }) if e as usize == k))
        });
        let c1 = halfswap::lanes_only(pr, roots, k);
        for g in &mesa[..nm] {
            let (c, Some(d)) = (g.0, g.1) else { continue };
            let lone = |c: u8| conv_form[k][c as usize] == Some(false) && tree[k] & 1 << c == 0;
            /* or its odd lane a tree's, read first, its even lane a lone
             * colour lane: the same conversion, at the load
             * (deqp_varyload2_rnd46's `vec4(0, c * b, a, 0)` of `a`, `b`
             * packed as x, y: `V2F32_TO_V2F16 r0, r1^, r0^`, `b` for the
             * product, `a` the high half; fsload_disc_col) */
            let tree_first = |c: u8| conv_form[k][c as usize] == Some(false) && tree[k] & 1 << c != 0;
            if c & 1 == 1 && d + 1 == c && (lone(c) || tree_first(c)) && lone(d) && (!halves || c1) {
                conv_form[k][c as usize] = Some(true);
                conv_form[k][d as usize] = Some(true);
                out.swap[k] |= 1 << d;
                let i = ours[..no].iter().position(|o| o.0 == d).ok_or(MaliError::Defect(Defect::IrIndex))?;
                ours[i] = (c, Some(d));
                let j = ours[..no].iter().position(|o| *o == (c, None)).ok_or(MaliError::Defect(Defect::IrIndex))?;
                ours.copy_within(j + 1..no, j);
                no -= 1;
            }
        }
        /* a tree's pair Mesa makes with its odd lane low ([`odd_first`]):
         * the conversion [`convert`] has, its lanes the other way round
         * ([`Conversions::swap`]) */
        for g in mesa[..nm].iter_mut() {
            let (c, Some(d)) = (g.0, g.1) else { continue };
            if c & 1 == 1 && d + 1 == c && odd_first(d) && ours[..no].contains(&(d, Some(c))) {
                *g = (d, Some(c));
                out.swap[k] |= 1 << d;
            }
        }
        /* a colour word that is a pair swapped ([`Leaf::Half`] with
         * `.h10`), the colour's first read of the pair: the odd lane's
         * `f2fmp` stands first at the store and `nir_opt_vectorize` keeps
         * it low, so the swap is the conversion's operand order and the
         * word is the conversion itself (step FO5 of docs/notes/mali
         * -fsopform-lowering.md; deqp_fsopform_ho_rnd_expr89's `vec4(c, c,
         * b, a)` of `a`, `b` packed as x, y: `V2F32_TO_V2F16 r0, r1^,
         * r0^`, then `MOV.i32` of it). Only where no tree and no other
         * leaf reads the pair's lanes: a pair read in order first keeps
         * the even lane low (deqp_fsopform_ho_attrloc_vec2's `vec4(a.xy,
         * a.yx)`), and one read in order after it has no reference. Nor
         * has one beside an indexed uniform element's word
         * (sweep128_uniidxj reads its pair in order; `vec4(v.gr,
         * fcols[fidx].ba)` stays refused, tests/mali_sweep_shrink.rs) */
        for g in mesa[..nm].iter_mut().filter(|_| f.nubo == 0) {
            let (c, Some(d)) = (g.0, g.1) else { continue };
            let swapped =
                |x: &P| matches!(*x, P::Leaf(Leaf::Half { k: j, h, swz: Swz::H10 }) if j as usize == k && 2 * h == d);
            let reads = |x: &P| lanes_of(x).into_iter().flatten().any(|(j, l)| j as usize == k && l & !1 == d);
            let word = roots.iter().any(|&r| swapped(&pr.nodes[r.ix()]));
            let alone = pr.nodes[..pr.n].iter().all(|x| !reads(x) || swapped(x));
            if c & 1 == 1 && d + 1 == c && word && alone && tree[k] >> d & 3 == 0 && ours[..no].contains(&(d, Some(c)))
            {
                *g = (d, Some(c));
                out.swap[k] |= 1 << d;
            }
        }
        /* the same conversions; a tree's at the load, in Mesa's order */
        let same = nm == no && mesa[..nm].iter().all(|g| ours[..no].contains(g));
        if !same {
            return Err(MaliError::FsVaryingLoad);
        }
        let mut n_at = 0;
        for g in mesa[..nm].iter().filter(|g| tree[k] & 1 << g.0 != 0) {
            /* a conversion whose lanes are all of a variable read first
             * after this load's place stands where that variable's
             * `f2fmp` stands, its first read (gm2_vload_5: slot 1's (z, w),
             * v_b.xy, converted after `v_n + v_t`, before slot 2's load);
             * one with a lane of the variable the load stands for, at the
             * load */
            let at = g.1.map_or(owner_key(g.0), |d| owner_key(g.0).min(owner_key(d)));
            if !out.lazy[k] && at > f.varyings[k].key() {
                *out.later.get_mut(out.n_later).ok_or(MaliError::Defect(Defect::IrIndex))? = (at, k as u8, g.0);
                out.n_later += 1;
            } else {
                out.at_load[k][n_at] = g.0;
                n_at += 1;
            }
        }
    }
    /* the colour's own conversions, at the store, in the colour's order
     * across the loads (fsconv_cpq: q.y of slot 0, c.z of slot 1, then p.x
     * of slot 0) */
    for r in colour_leaves(roots, wide) {
        for (k, c) in lanes_of(&pr.nodes[r.ix()]).into_iter().flatten() {
            /* the conversion's first lane: a pair's even one (the pairs
             * Mesa makes with the odd lane first are refused above) */
            let form = conv_form.get(k as usize).and_then(|x| x.get(c as usize)).copied().flatten();
            let Some(pair) = form else { return Err(MaliError::Defect(Defect::IrIndex)) };
            let c = match pair {
                true if out.swap.get(k as usize).is_some_and(|m| m & 1 << (c & !1) != 0) => c | 1,
                true => c & !1,
                false => c,
            };
            let tree_lane = tree.get(k as usize).is_some_and(|t| t & 1 << c != 0);
            /* a colour lane of the load a computed coordinate's pair is
             * converted from stands at the load, after the pair: the link
             * made the colour's varying and the coordinate's one
             * (deqp_texcoord_disc_texture, deqp_irx_disc_static_loop
             * _texture: `V2F32_TO_V2F16 r0, r0^, r1^`, then `FADD.f32
             * r1.h0, r2^, 0x0.neg` of z, before the coordinate's
             * `FMA.v2f16`) */
            if !tree_lane && coord_load == Some(k) {
                let at = out.at_load.get_mut(k as usize).ok_or(MaliError::Defect(Defect::IrIndex))?;
                if !at.contains(&c) {
                    let n_at = at.iter().position(|&x| x == NO_LANE).ok_or(MaliError::Defect(Defect::IrIndex))?;
                    at[n_at] = c;
                }
                continue;
            }
            if !tree_lane && !out.at_store[..out.n].contains(&(k, c)) {
                *out.at_store.get_mut(out.n).ok_or(MaliError::Defect(Defect::IrIndex))? = (k, c);
                out.n += 1;
            }
        }
    }
    Ok(out)
}

/// Per colour word, the varying lane leaf beside an fp32 operation in that
/// word ([`Leaf::Pack`] of the operation and a [`Leaf::Splat`]), when that
/// operation reads a raw fp32 word of the same load ([`Leaf::Word`]) and
/// nothing else reads the leaf: the colour is an fp32 vector of that load
/// (GLSL lowers no part of it to fp16, `d * vec4(.., float(b), 1.0)` of an
/// int `b`), so the leaf's lane is the colour's own, converted at the store
/// in the colour's lane order after the operation, not at the load
/// (deqp_defects_irindex_cmp19 and deqp_fsopform_ip_sconv_frag19: Mesa's
/// `f2f16 %5` of `fmul %4.z, %2`, then `f2f16 %4.w`; `FMA.f32`, then the
/// two `FADD.f32 .h0`).
pub(super) fn wide_colour_lanes(pr: &Pairs, roots: [PairId; 2]) -> [Option<PairId>; 2] {
    let reads_word = |x: PairId, k: u8| {
        let mut stack = [PairId::NONE; 16];
        let mut n = 1;
        stack[0] = x;
        let mut seen = 0u32;
        while n > 0 {
            n -= 1;
            let y = stack[n];
            match pr.nodes[y.ix()] {
                P::Leaf(Leaf::Word { k: j, .. }) if j == k => return true,
                P::Op(a, s) => {
                    for &z in &s[..a.arity().min(3)] {
                        if seen < 64 && n < stack.len() {
                            stack[n] = z;
                            n += 1;
                            seen += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        false
    };
    let read_elsewhere = |y: PairId| {
        (0..pr.n).any(|i| {
            !roots.contains(&PairId::new(i))
                && match pr.nodes[i] {
                    P::Op(a, s) => s[..a.arity().min(3)].contains(&y),
                    P::Leaf(Leaf::Pack { x, y: z }) => x == y || z == y,
                    P::Leaf(Leaf::Lane { x, .. } | Leaf::Zext(x)) => x == y,
                    _ => false,
                }
        })
    };
    roots.map(|r| match pr.nodes[r.ix()] {
        P::Leaf(Leaf::Pack { x, y }) => match (pr.nodes[x.ix()], pr.nodes[y.ix()]) {
            (P::Op(..), P::Leaf(Leaf::Splat { k, .. })) if reads_word(x, k) && !read_elsewhere(y) => Some(y),
            _ => None,
        },
        _ => None,
    })
}

/// The colour's leaves in its lane order: each root, then the lane leaf
/// [`wide_colour_lanes`] finds in it.
fn colour_leaves(roots: [PairId; 2], wide: [Option<PairId>; 2]) -> impl Iterator<Item = PairId> {
    [Some(roots[0]), wide[0], Some(roots[1]), wide[1]].into_iter().flatten()
}

/// The varying lanes (load, lane) a pair-graph leaf reads.
pub(super) fn leaf_lanes(x: &P) -> [Option<(u8, u8)>; 2] {
    match *x {
        P::Leaf(Leaf::Half { k, h, swz: Swz::H10 }) => [Some((k, 2 * h + 1)), Some((k, 2 * h))],
        P::Leaf(Leaf::Half { k, h, .. }) => [Some((k, 2 * h)), Some((k, 2 * h + 1))],
        P::Leaf(Leaf::Splat { k, c } | Leaf::Mk { k, c, .. } | Leaf::MkInt { k, c, .. }) => [Some((k, c)), None],
        P::Leaf(Leaf::Lanes { k, c, e, d }) => [Some((k, c)), Some((e, d))],
        _ => [None, None],
    }
}

/// Location `l` is a varying array's element of two or more lanes that is
/// the only variable of its slot `slot`: its one vector `f2fmp` stands at
/// the element's read, which is where its load stands, so its conversions
/// are at the load as a plain vector varying's are, not lazy
/// (deqp_cfold2_const_other_inot and deqp_cfold4_idx_varying_vec4_dyn
/// _staticloop's `res += var[i]`: each element's load, both its
/// `V2F32_TO_V2F16`, then the sum's two `FADD.v2f16`).
fn element_alone(f: &Fs<'_>, l: usize, slot: u8) -> bool {
    f.var_comps[l] >= 2
        && (0..MAX_VARYINGS).filter(|&m| f.lane_of[m].iter().flatten().any(|&(s, _)| s == slot)).count() == 1
}

/// Load `k` is a varying array's element alone in its slot
/// ([`element_alone`]), or a slot of elements of one array alone
/// ([`elements_of_one_array`]), that an unrolled loop reads: its node stands at the
/// loop's last instruction ([`walk_loop`]), after the instruction that
/// loaded it. The front end loads every element where the loop's body
/// indexes the array, while Mesa's unrolled body loads `var[i]` in pass
/// `i`, right before the pass's operations: such a load stands at its
/// first reader (deqp_cfold4_idx_varying_vec4_dyn_staticloop's `res +=
/// var[i]` for `i < 4`: each element's load and both its `V2F32_TO_V2F16`,
/// then that pass's two `FADD.v2f16`).
pub(super) fn unrolled_element(f: &Fs<'_>, k: usize) -> bool {
    let Some(v) = f.varyings.get(k) else { return false };
    let slot = v.location;
    let Some(l) = (0..MAX_VARYINGS).find(|&l| f.lane_of[l].iter().flatten().any(|&(s, _)| s == slot)) else {
        return false;
    };
    let element = f.arr_el >> l & 1 != 0 || f.arr_el.checked_shr(l as u32 + 1).is_some_and(|x| x & 1 != 0);
    let input =
        f.nir.nodes[..f.nir.n].iter().position(|x| matches!(x.kind, Kind::Input { loc, .. } if loc as usize == l));
    element
        && (element_alone(f, l, slot) || elements_of_one_array(f, slot))
        && input.is_some_and(|n| f.key(Val::Lane(n as u16, 0)) > v.key() && f.pass[n] != 0)
}

/// Every variable of slot `slot` is an element of one varying array
/// (`vec2 var[4]`'s `var[2]` and `var[3]`, packed into one slot). Its
/// conversions are lazy ([`Conversions::lazy`]), each element's at its
/// read; in an unrolled loop the load is sunk with them, to the first
/// reader, after the passes before it ([`unrolled_element`];
/// deqp_posvaryres_var_vec2_sloop: the first `FADD.v2f16` of `var[0] +
/// var[1]`, then `LD_VAR_BUF_IMM ... index:0x10` and the `V2F32_TO_V2F16`
/// of `var[2]`).
fn elements_of_one_array(f: &Fs<'_>, slot: u8) -> bool {
    let element = |l: usize| f.arr_el >> l & 1 != 0 || f.arr_el.checked_shr(l as u32 + 1).is_some_and(|x| x & 1 != 0);
    let base = |l: usize| {
        let mut b = l;
        while b > 0 && b < 32 && f.arr_el >> b & 1 != 0 {
            b -= 1;
        }
        b
    };
    let mut first = None;
    for l in (0..MAX_VARYINGS).filter(|&l| f.lane_of[l].iter().flatten().any(|&(s, _)| s == slot)) {
        if !element(l) || first.is_some_and(|b| b != base(l)) {
            return false;
        }
        first = Some(base(l));
    }
    first.is_some()
}

/// Where the fp16 conversions of the loads stand ([`conversion_order`]):
/// those of the fp16 trees at their load (each load's first lanes, in
/// order, padded with [`NO_LANE`]) or, for a variable read first after its
/// load's place, at that read ((key, load, first lane), `n_later` of
/// them), the colour's own at its store, in the colour's order ((load,
/// first lane), `n` of them).
pub(super) struct Conversions {
    pub(super) at_load: [[u8; 4]; MAX_VARYINGS],
    /// A load of a varying array's elements: its tree conversions stand at
    /// their first reader, not at the load (each element is its own
    /// variable, its `f2fmp` where the element is read; `nir_opt_vectorize`
    /// makes an aligned pair one at the first lane's place:
    /// deqp_mixprec3_vary_array_static's second `V2F32_TO_V2F16` after
    /// the first `FADD.v2f16`).
    pub(super) lazy: [bool; MAX_VARYINGS],
    /// Per load, the even lanes of the pairs converted with their odd lane
    /// low (`V2F32_TO_V2F16 r0, r1^, r0^`, the even lane the high half:
    /// deqp_varyload_rnd31), one bit each.
    pub(super) swap: [u8; MAX_VARYINGS],
    pub(super) at_store: [(u8, u8); 8],
    pub(super) n: usize,
    pub(super) later: [(u32, u8, u8); 8],
    pub(super) n_later: usize,
}

/// `op` is `sin`, `cos`, `log2`, `exp2` or `pow` ([`transc_rows`]).
pub(super) const fn is_transc(op: Alu) -> bool {
    matches!(op, Alu::Fsin | Alu::Fcos | Alu::Flog2 | Alu::Fexp2 | Alu::Fpow)
}

/// Lane `v` is `sin`, `cos` or `log2` of a varying's lane, evaluated on
/// the load's fp32 word ([`Leaf::RawLane`]).
pub(super) fn raw_transc(f: &Fs<'_>, v: Val) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fsin | Alu::Fcos | Alu::Flog2, [x, ..])) => f.varying_lane(x),
        Some((Alu::Fpow, [x, y, _])) => f.varying_lane(x) && f.varying_lane(y),
        _ => false,
    }
}

/// Lane `v`'s tree holds one of [`raw_transc`]'s.
pub(super) fn has_raw_transc(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match f.alu_of(v) {
        _ if raw_transc(f, v) => true,
        Some((op, s)) if depth < 8 => {
            s[..op.arity()].iter().any(|&x| x != Val::Undef && has_raw_transc(f, x, depth + 1))
        }
        _ => false,
    }
}

/// Lane `v` is a constant, or operations on constants alone.
pub(super) fn const_tree(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match (v, f.alu_of(v)) {
        (Val::Const(_), _) => true,
        (_, Some((op, s))) if depth < 8 => s[..op.arity()].iter().all(|&x| const_tree(f, x, depth + 1)),
        _ => false,
    }
}

/// `op` is `ddx` or `ddy` ([`Alu::Fddx`]).
pub(super) const fn is_deriv(op: Alu) -> bool {
    matches!(op, Alu::Fddx | Alu::Fddy)
}

/// Lane `v` is one of [`is_transc`]'s or [`is_deriv`]'s (an operation of
/// one lane, which `nir_opt_vectorize` pairs with nothing here), or sums,
/// products and fnegs with one among them ([`lane_tree`]'s forms).
pub(super) fn has_lane_op(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match f.alu_of(v) {
        Some((op, _)) if is_transc(op) || is_deriv(op) => true,
        Some((Alu::Fadd | Alu::Fmul | Alu::Fneg, s)) if depth < 8 => {
            s[..2].iter().any(|&x| x != Val::Undef && has_lane_op(f, x, depth + 1))
        }
        _ => false,
    }
}

/// Lane `v` is a `pow`, or sums, products and `ffma`s with one among them
/// ([`lone_tree`]).
pub(super) fn has_pow(f: &Fs<'_>, v: Val, depth: u8) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fpow, _)) => true,
        Some((op @ (Alu::Fadd | Alu::Fmul | Alu::Ffma), s)) if depth < 8 => {
            s[..op.arity()].iter().any(|&x| has_pow(f, x, depth + 1))
        }
        _ => false,
    }
}

/// Lane `v` is fadds whose leaves are a float array's indexed reads
/// ([`Fs::ubo_read`]), the form [`scalar`] takes.
pub(super) fn sum_of_reads(f: &Fs<'_>, v: Val) -> bool {
    match f.alu_of(v) {
        Some((Alu::Fadd, s)) => s[..2].iter().all(|&x| sum_of_reads(f, x)),
        Some(_) => false,
        None => f.ubo_read(v).is_some() || f.ubo_word(v, None).is_some(),
    }
}
