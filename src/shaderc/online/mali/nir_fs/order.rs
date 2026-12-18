// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The IR's value order and the facts the walk reads of the IR before it
//! starts (grafted locals, swapped compares, counters).

use super::*;

/// NIR's program order, as a key per IR instruction (`u32::MAX` for one no
/// store needs). GLSL's front end emits a constructor's component
/// assignments to a temporary before the statement that uses it
/// (ast_function.cpp `emit_inline_vector_constructor`), and glsl_to_nir
/// visits each statement's tree children first, left to right, loading a
/// variable where it is visited; so `v_color * vec4(v_uv, 1.0, 1.0)` loads
/// v_uv first (sel_v_color_uv) and `(v_c + v_d) * v_e` loads v_e after
/// the sum (sel_v_sum_times). The front end's IR is that tree order, but it
/// stores a constructor's lanes to a local where the constructor stands:
/// so an instruction's place is its statement (the first store, to a local
/// or an output, whose source tree holds it through arithmetic), then its
/// IR index.
///
/// `substituted`: the shader holds a highp local's island
/// ([`Fs::hp_local`]). There Mesa's first NIR has a built-in's argument
/// expression once for each read of the parameter (`normalize(l + eye)` is
/// `(l + eye) * inversesqrt(dot(l + eye, l + eye))`, three `fadd`s that
/// `nir_opt_cse` makes one where the first stands), so the argument is no
/// statement of its own and moves with the statement its call was grafted
/// into (gm2_terrtex_5: the `fadd`s of `h` after the products of `spe`'s
/// statement, `%158`-`%160` of the drm-shim's NIR).
pub fn order_keys(m: &Module<'_>, keys: &mut [u32], substituted: bool) {
    let n = m.instrs.len().min(MAX_VALUES).min(keys.len());
    let mut grafted = grafted_locals(m, n, substituted);
    call_argument_locals(m, n, &mut grafted);
    /* an `if`'s condition tree is placed by the condition's own
     * instruction (the `if` stands right after it) */
    let conds = m.nodes.iter().filter_map(|nd| match *nd {
        Node::If { cond, .. } => Some((cond.val.0 as usize, cond.val)),
        _ => None,
    });
    let stores = (0..n).filter_map(|i| match m.instrs[i] {
        ir::Op::StoreLocal { local, .. } if grafted.get(local.0 as usize).is_some_and(|g| g.is_some()) => None,
        ir::Op::StoreLocal { src, .. } | ir::Op::StoreOutput { src, .. } => Some((i, src.val)),
        _ => None,
    });
    /* a `discard` is its own statement (the `demote_if` stands where its
     * `if` did, after the condition) */
    let discards = (0..n).filter_map(|i| matches!(m.instrs[i], ir::Op::Discard).then_some((i, ir::ValueId(i as u32))));
    /* a value one instruction reads twice (`dot(x, x)`, the inlined
     * `length(x)`) is a parameter GLSL's front end assigned to a temporary
     * before the call, which stays its own statement when the body reads
     * it more than once (`opt_tree_grafting` grafts a temporary with one
     * use only): the value and its tree are computed at the value's own
     * place (measured: femtovg's `length(max(d, 0.0))`, whose clamps
     * stand before `min(max(d.x, d.y), 0.0)` in
     * fvg_fill_color_nodiscard.expect.json) */
    let params = (0..n).filter_map(|i| match m.instrs[i] {
        ir::Op::Alu(a, s) => {
            let k = ir_arity(a);
            let twice = (0..k).any(|p| (p + 1..k).any(|q| s[p].val == s[q].val));
            let expr = twice && !substituted && matches!(m.instrs.get(s[0].val.0 as usize), Some(ir::Op::Alu(..)));
            expr.then_some((s[0].val.0 as usize, s[0].val))
        }
        _ => None,
    });
    /* every instruction before an `if` belongs to a statement before it
     * (the front end lowers statements in order, the condition last), and
     * GLSL emits those statements before the `if`, an inlined call's body
     * among them (`strokeMask()` is computed before `scissorMask`'s `if`
     * in fvgtest_cover.expect.json, though the constructor that reads it
     * stands after): their place is at most the `if`'s */
    for nd in m.nodes {
        let Node::If { cond, .. } = *nd else { continue };
        let c = cond.val.0;
        for (v, k) in keys.iter_mut().enumerate().take((c as usize).min(n)) {
            *k = (*k).min(c << 16 | v as u32);
        }
    }
    /* a `?:` whose condition is no constant is GLSL's `conditional_tmp`:
     * ast_to_hir emits an `if` assigning it while the expression around it
     * is still being built, so it stands before that statement, a vector
     * constructor's component assignments included (`nir_opt_peephole_select`
     * then leaves its `bcsel` there). Placed by the constructor's first
     * assignment, below every key of that statement (measured:
     * intuni_ishr.expect.json, `s < 0 ? 1.0 : 0.0` the third lane, its
     * `ICMP_OR` and `CSEL` before the first lane's `U8_TO_F32`) */
    let ternaries = (0..n).filter_map(|i| match m.instrs[i] {
        ir::Op::Alu(AluOp::Bcsel, s)
            if !matches!(m.def(s[0].val), Some(ir::Op::ConstBool(_)))
                && !super::ffwd_pow::ffwd_ir(m, &s)
                && !super::asincos::asin_colour::expansion_end(m, i) =>
        {
            let at = (i + 1..n)
                .find(|&j| matches!(m.instrs[j], ir::Op::StoreLocal { src, .. } if src.val.0 as usize == i))?;
            let ir::Op::StoreLocal { local, write_mask, .. } = m.instrs[at] else { return None };
            if write_mask == 0xf || super::fselect::whole_store(m, &s, local, write_mask) {
                return None;
            }
            /* the constructor's first assignment: the earliest store to the
             * local with no read of it in between */
            let mut first = at;
            for j in (0..at).rev() {
                match m.instrs[j] {
                    ir::Op::LoadLocal { local: l, .. } if l == local => break,
                    ir::Op::StoreLocal { local: l, write_mask: w, .. } if l == local && w != 0xf => first = j,
                    ir::Op::StoreLocal { local: l, .. } if l == local => break,
                    _ => {}
                }
            }
            /* the constructor's first lane too (intloop_int_compare: the
             * four selects' compares and MUXes in lane order) */
            Some((first, ir::ValueId(i as u32)))
        }
        _ => None,
    });
    /* a `?:` inside a statement's arithmetic: its `if` stands before the
     * statement (the first store after it whose tree holds it, that of a
     * grafted local's assignment, not where the local is read), with
     * the tree of its condition and sides (measured: intbool_76_boolany's
     * `r = (u_b ? 0.5 : 0.0) + (any(u_bv) ? ..) + (all(u_bv) ? ..)`: the
     * three `CSEL`s and the `any` and `all` chains, then both `FADD`s) */
    let stored = |i: usize| {
        m.instrs[..n].iter().any(|op| {
            matches!(op, ir::Op::StoreLocal { src, .. } | ir::Op::StoreOutput { src, .. } if src.val.0 as usize == i)
        })
    };
    let nested = (0..n).filter(|&i| is_ternary(m, i) && !stored(i)).filter_map(|i| {
        let holds = |root: u32| {
            let mut stack = [0u32; MAX_VALUES];
            let (mut sp, mut found) = (1, false);
            stack[0] = root;
            while sp > 0 && !found {
                sp -= 1;
                let v = stack[sp] as usize;
                found = v == i;
                if let Some(ir::Op::Alu(a, srcs)) = m.instrs.get(v).filter(|_| v > i) {
                    for x in srcs.iter().take(a.arity()) {
                        if sp < stack.len() {
                            stack[sp] = x.val.0;
                            sp += 1;
                        }
                    }
                }
            }
            found
        };
        let at = (i + 1..n).find(|&j| {
            matches!(m.instrs[j], ir::Op::StoreLocal { src, .. } | ir::Op::StoreOutput { src, .. } if holds(src.val.0))
        })?;
        Some((at, ir::ValueId(i as u32)))
    });
    for (first, root) in ternaries.chain(nested) {
        let mut stack = [0u32; MAX_VALUES];
        let mut under = [false; MAX_VALUES];
        let mut sp = 1;
        stack[0] = root.0;
        while sp > 0 {
            sp -= 1;
            let v = stack[sp] as usize;
            if v >= n || under[v] {
                continue;
            }
            under[v] = true;
            keys[v] = keys[v].min(((first as u32) << 16).saturating_sub(0x8000) + v as u32);
            if let ir::Op::Alu(a, srcs) = m.instrs[v] {
                for s in srcs.iter().take(a.arity()) {
                    if sp < stack.len() {
                        stack[sp] = s.val.0;
                        sp += 1;
                    }
                }
            }
        }
    }
    for (i, root) in stores.chain(conds).chain(params).chain(discards) {
        if i >= n {
            continue;
        }
        keys[i] = keys[i].min((i as u32) << 16 | i as u32);
        /* each value is pushed once (`under`), so the stack holds them all;
         * with each, the place its key takes: its own index, or, inside a
         * grafted local's tree, the index of the read the tree was grafted
         * into (glsl_to_nir visits the grafted rvalue where the
         * dereference stood: texmore_48's `a` and `f`, `textureLod` and
         * `texelFetch` of earlier statements, are emitted after the
         * `texture` the colour's constructor names first, texmore_48.stderr
         * `%22`-`%25`) */
        let mut under = [false; MAX_VALUES];
        let mut stack = [(0u32, u32::MAX); MAX_VALUES];
        let mut sp = 1;
        stack[0] = (root.0, u32::MAX);
        while sp > 0 {
            sp -= 1;
            let (v, pos) = stack[sp];
            let v = v as usize;
            if v >= n || under[v] {
                continue;
            }
            under[v] = true;
            let at = if pos == u32::MAX { v as u32 } else { pos };
            keys[v] = keys[v].min((i as u32) << 16 | at);
            let mut child = |x: u32, pos: u32| {
                if (x as usize) < n && !under[x as usize] && sp < stack.len() {
                    stack[sp] = (x, pos);
                    sp += 1;
                }
            };
            match m.instrs[v] {
                ir::Op::Alu(a, srcs) => srcs.iter().take(a.arity()).for_each(|s| child(s.val.0, pos)),
                /* a look-up's coordinate is visited as its child, and so
                 * is its bias (`nir_tex_src_bias`; an fp16 bias tree is
                 * computed before the look-up, [`bias_fp16`]) */
                ir::Op::Tex { coord, lod, .. } => {
                    child(coord.val.0, pos);
                    if let ir::TexLod::Bias(b) = lod {
                        child(b.val.0, pos);
                    }
                }
                /* and an indexed uniform read's index (builtin_45's `idx +
                 * i`, an int sum the walk keeps as a node) */
                ir::Op::LoadUniformIdx { index, .. } => child(index.val.0, pos),
                /* a grafted local's one read is its stored tree, placed at
                 * the read (an outer read's place holds for a tree grafted
                 * into a grafted tree) */
                ir::Op::LoadLocal { local, index: None, .. } => {
                    if let Some(src) = grafted.get(local.0 as usize).copied().flatten() {
                        child(src.0, if pos == u32::MAX { v as u32 } else { pos })
                    }
                }
                _ => {}
            }
        }
    }
    call_returns(m, n, keys);
    swapped_compares(m, n, &grafted, keys);
}

/// An inlined call's return expression of `?:` values is its own GLSL
/// statement (`retval = a * b`), emitted before the next call's parameter
/// assignments: so an operation of the statement at `S` whose operands
/// are all `?:` trees placed before `S` (`order_keys`'s ternaries, keyed
/// `S << 16 - 0x8000 + v`), and after which a separate statement's store
/// stands before a further `?:` of `S`, takes their place, by its index.
/// Measured: deqp_mixprec_cmpmat2, `compare_vec2(a[0], b[0]) *
/// compare_vec2(a[1], b[1])`, column 0's `fmax` before column 1's `fadd`
/// (the drm-shim's NIR); `compare_vec4`'s products of four calls in one
/// return stay after every call (deqp_mixprec_cmpv4), and inside
/// `compare_mat4` stand before the next column's calls
/// (deqp_fclane3_uapi_mat_array, deqp_audit_f1_uniform_info_mat4_fs).
pub(super) fn call_returns(m: &Module<'_>, n: usize, keys: &mut [u32]) {
    let mut moved = [false; MAX_VALUES];
    for i in 0..n {
        let ir::Op::Alu(a, srcs) = m.instrs[i] else { continue };
        let s = keys[i] >> 16;
        if keys[i] == u32::MAX || keys[i] & 0xffff != i as u32 || s == 0 {
            continue;
        }
        let base = (s << 16).saturating_sub(0x8000);
        let placed = |k: u32| k >= base && k < s << 16;
        let operands = srcs
            .iter()
            .take(a.arity())
            .all(|x| matches!(m.instrs.get(x.val.0 as usize), Some(ir::Op::Alu(..))) && placed(keys[x.val.0 as usize]));
        if !operands {
            continue;
        }
        /* a separate statement's store after it, then a further `?:` of
         * `S`: the next call's (a product of more than two calls,
         * `compare_vec4`'s within `compare_mat4`, moves link by link) */
        let foreign = (i + 1..n)
            .find(|&j| matches!(m.instrs[j], ir::Op::StoreLocal { .. } | ir::Op::StoreOutput { .. }) && keys[j] < base);
        if foreign.is_some_and(|j| (j + 1..n).any(|t| placed(keys[t]) && is_ternary(m, t))) {
            keys[i] = base + i as u32;
            moved[i] = true;
        }
    }
    /* one return's product of more than two calls (`compare_vec4`'s
     * `t0 * t1 * t2 * t3`) is one statement after its last call: each link
     * stands where the last one does (deqp_fclane3_uapi_mat_array: a
     * column's two `FADD_IMM.v2f16`, then its `FMAX`es) */
    for i in (0..n).rev() {
        if !moved[i] {
            continue;
        }
        let link = (i + 1..n).find(|&u| {
            moved[u]
                && matches!(m.instrs[u], ir::Op::Alu(AluOp::Fmul, s)
                    if s[0].val.0 as usize == i && is_ternary(m, s[1].val.0 as usize))
        });
        if let Some(u) = link {
            keys[i] = keys[u];
        }
    }
}

/// Whether `den` is the denominator of the front end's `smoothstep`: `e1 +
/// fneg(e0)` of run-time operands (builtin_call.rs `"smoothstep"`).
pub(super) fn smoothstep_den(m: &Module<'_>, den: ir::ValueId) -> bool {
    let Some(ir::Op::Alu(AluOp::Fadd, d)) = m.def(den) else { return false };
    matches!(m.def(d[1].val), Some(ir::Op::Alu(AluOp::Fneg, _)))
}

/// Whether `num * rcp` is the front end's `smoothstep` quotient, `(x +
/// fneg(e0)) * frcp(e1 + fneg(e0))` with the one `fneg(e0)` in both sums.
pub(super) fn smoothstep_quotient(m: &Module<'_>, num: ir::ValueId, rcp: ir::ValueId) -> bool {
    let Some(ir::Op::Alu(AluOp::Frcp, r)) = m.def(rcp) else { return false };
    let Some(ir::Op::Alu(AluOp::Fadd, a)) = m.def(num) else { return false };
    let Some(ir::Op::Alu(AluOp::Fadd, d)) = m.def(r[0].val) else { return false };
    smoothstep_den(m, r[0].val) && a[1].val == d[1].val
}

/// GLSL IR has no `>` or `<=`: ast_to_hir makes a scalar `a > b` and `a <=
/// b` the `b < a` and `b >= a` of swapped operands (ast_to_hir.cpp:1574-1581),
/// and glsl_to_nir visits a tree's operands in order, so `b`'s tree is
/// emitted before `a`'s. The IR keeps `a`'s tree first (`Flt(b, a)`,
/// `Fle(a, b)`): within the statement, the tree of NIR's first source
/// (`Flt`'s first, `Fle`'s second, `fge(b, a)`) takes the earlier places
/// and the other tree the later ones, each in its own order (measured: the
/// `isOk` of deqp_constop_ce_floor_fs, `abs(a - b) <= eps * abs(b) + eps`:
/// `FMA.f32` of the right side, then `FADD.f32` of `a - b`). So is a vector
/// `lessThanEqual(x, y)`, the built-in's `gequal(y, x)` (builtin_functions.cpp
/// `_lessThanEqual`, swapped) whose parameters' temporaries are grafted
/// into it: Mesa's NIR has `fge_pan(y, x)` with `y`'s tree first in each
/// dEQP `isOk` measured on the drm-shim (deqp_varylink_swz_xx,
/// deqp_fcfp16_int_to_vec3, _vcomb_int_ivec2_int_vec4, _ivec4_to_vec2:
/// `fabs`, `ffma` of `eps * abs(b) + eps`, then `a - b`); where the bytes
/// have `a - b` first, the pre-RA scheduler put it there (sched.rs). A
/// vector `Flt` keeps its order: taking it too moved deqp_fsint_step_*. A
/// vector `Ilt`/`Ile` takes the trees' order: `greaterThan(in0, in1)` of
/// `mediump ivec2 in0 = ivec2(v_in0.wy)` is `ilt(in1, in0)`, `in1`'s load
/// and `F32_TO_S32`s first (deqp_audit_l1_op_greaterthan_mediump_ivec2_fs).
/// So is `clamp(x, lo, hi)`, the inlined `min(max(x, lo), hi)` whose
/// parameters are grafted into the body: the front end reads every
/// argument before the `fmax`, glsl_to_nir visits `max`'s tree before
/// `hi` (deqp_arith_op_common_clamp_fs_mediump: `in2`'s load and
/// conversion after the `FMAX.v2f16`).
pub(super) fn swapped_compares(
    m: &Module<'_>,
    n: usize,
    grafted: &[Option<ir::ValueId>; MAX_LOCALS],
    keys: &mut [u32],
) {
    for v in 0..n {
        let ir::Op::Alu(op @ (AluOp::Flt | AluOp::Fle | AluOp::Ilt | AluOp::Ile | AluOp::Fmin | AluOp::Fmul), s) =
            m.instrs[v]
        else {
            continue;
        };
        /* a vector `Flt`/`Fle` of two locals each stored once from a
         * varying load (`greaterThan(in0, in1)` of `highp vec2 in0 =
         * v_in0.xz`, ...): copy propagation leaves NIR's two loads where
         * the compare reads them, in its sources' order (`flt(in1, in0)`,
         * `fge(in1, in0)` for `lessThanEqual(in0, in1)`), before
         * `nir_opt_move` sinks them to it ([`move_loads`]: the second stays,
         * the first goes after it). So the first source's load takes the
         * earlier key (deqp_mixprec4_gt_vec2, _le_vec2: `v_in0`, index 0x0,
         * loaded first; _ge_vec4, deqp_mixprec3_hp_bvec4 as before) */
        if matches!(op, AluOp::Flt | AluOp::Fle) && width_of(m, ir::ValueId(v as u32)) != 1 && keys[v] != u32::MAX {
            let load = |k: usize| {
                let Some(&ir::Op::LoadLocal { local, index: None, .. }) = m.instrs.get(s[k].val.0 as usize) else {
                    return None;
                };
                let mut st =
                    (0..n).filter(|&j| matches!(m.instrs[j], ir::Op::StoreLocal { local: l, .. } if l == local));
                let (Some(j), None) = (st.next(), st.next()) else { return None };
                let ir::Op::StoreLocal { src, index: None, .. } = m.instrs[j] else { return None };
                let u = src.val.0 as usize;
                matches!(m.instrs.get(u), Some(ir::Op::LoadInput { slot: IoSlot::Varying(_), .. })).then_some(u)
            };
            let (p, q) = if op == AluOp::Flt { (0, 1) } else { (1, 0) };
            /* (a vector `Fle` of other operands takes the trees' order
             * below) */
            if let (Some(x), Some(y)) = (load(p), load(q)) {
                if x != y && keys[x] > keys[y] && keys[x] != u32::MAX {
                    keys.swap(x, y);
                }
                continue;
            }
        }
        /* `smoothstep(e0, e1, x)`'s quotient: the built-in's `edge0` is read
         * twice and stays its parameter's temporary, `x` and `edge1` are
         * grafted into `(x - edge0) / (edge1 - edge0)`, so glsl_to_nir
         * visits `x - edge0` whole before `edge1` (deqp_arith_op_common
         * _smoothstep_fs_mediump: `in0`'s load, `in2`'s, the `FADD.v2f16`
         * of `x - e0`, then `in1`'s load) */
        let quotient = op == AluOp::Fmul && smoothstep_quotient(m, s[0].val, s[1].val);
        if op == AluOp::Fmul && !quotient {
            continue;
        }
        if keys[v] == u32::MAX
            || (!matches!(op, AluOp::Fmin | AluOp::Fmul | AluOp::Fle | AluOp::Ilt | AluOp::Ile)
                && m.comps_of(ir::ValueId(v as u32)) != 1)
        {
            continue;
        }
        if op == AluOp::Fmin && !matches!(m.instrs.get(s[0].val.0 as usize), Some(ir::Op::Alu(AluOp::Fmax, _))) {
            continue;
        }
        let (first, second) = match op {
            AluOp::Flt | AluOp::Ilt | AluOp::Fmin | AluOp::Fmul => (s[0].val, s[1].val),
            _ => (s[1].val, s[0].val),
        };
        /* each tree's instructions of the statement, a grafted local's read
         * through to its tree; one in both is the first tree's */
        let mut tree = [0u8; MAX_VALUES];
        for (mark, root) in [(1u8, first), (2u8, second)] {
            let mut stack = [0u32; MAX_VALUES];
            let mut sp = 1;
            stack[0] = root.0;
            while sp > 0 {
                sp -= 1;
                let u = stack[sp] as usize;
                if u >= n || tree[u] != 0 || keys[u] >> 16 != keys[v] >> 16 || keys[u] >= keys[v] {
                    continue;
                }
                tree[u] = mark;
                let mut child = |x: u32| {
                    if sp < stack.len() {
                        stack[sp] = x;
                        sp += 1;
                    }
                };
                match m.instrs[u] {
                    ir::Op::Alu(a, srcs) => srcs.iter().take(a.arity()).for_each(|x| child(x.val.0)),
                    ir::Op::LoadLocal { local, index: None, .. } => {
                        if let Some(src) = grafted.get(local.0 as usize).copied().flatten() {
                            child(src.0)
                        }
                    }
                    _ => {}
                }
            }
        }
        /* the trees' places, in order, handed out first tree first */
        let mut places = [0u32; MAX_VALUES];
        let mut members = [0u16; MAX_VALUES];
        let mut k = 0;
        for u in (0..n).filter(|&u| tree[u] != 0) {
            places[k] = keys[u];
            members[k] = u as u16;
            k += 1;
        }
        places[..k].sort_unstable();
        members[..k].sort_unstable_by_key(|&u| (tree[u as usize], keys[u as usize]));
        for (u, place) in members[..k].iter().zip(places[..k].iter()) {
            keys[*u as usize] = *place;
        }
        /* a grafted local's tree stands where its read does (the clamp's
         * `hi` varying load at its read, after the `fmax`) */
        if op == AluOp::Fmin {
            for &u in &members[..k] {
                if let ir::Op::LoadLocal { local, index: None, .. } = m.instrs[u as usize] {
                    if let Some(src) = grafted.get(local.0 as usize).copied().flatten() {
                        if (src.0 as usize) < n && tree[src.0 as usize] != 0 {
                            keys[src.0 as usize] = keys[u as usize];
                        }
                    }
                }
            }
        }
    }
}

/// Instructions `st` and `ld` of `m` stand in one straight run of a node
/// list: the same list, no `if` and no loop between them.
fn one_run(m: &Module<'_>, st: usize, ld: usize) -> bool {
    let mut lists = [m.body; 64];
    let mut nl = 1;
    while nl > 0 {
        nl -= 1;
        /* the run `st` opened in this list, until a branch closes it */
        let mut open = false;
        for nd in m.nodes_of(lists[nl]) {
            match *nd {
                Node::Instr(i) if i.0 as usize == st => open = true,
                Node::Instr(i) if i.0 as usize == ld => return open,
                Node::Instr(_) => {}
                Node::If { then_, else_, .. } => {
                    if open || nl + 2 > lists.len() {
                        return false;
                    }
                    lists[nl] = then_;
                    lists[nl + 1] = else_;
                    nl += 2;
                }
                Node::Loop { body, .. } => {
                    if open || nl + 1 > lists.len() {
                        return false;
                    }
                    lists[nl] = body;
                    nl += 1;
                }
                _ => {}
            }
        }
        if open {
            return false;
        }
    }
    false
}

/// GLSL IR's `opt_tree_grafting` (glsl/opt_tree_grafting.cpp): a local
/// assigned once and read once has its assignment's tree grafted into the
/// read, so the tree is computed where the read stands, not where it was
/// assigned (measured: fbload_int.frag's `float y = gl_FragCoord.y *
/// u_flip.x + u_flip.y`, whose `ffma` follows `int(gl_FragCoord.x)`'s
/// `u2u32` in fbload_fbload_int.stderr). The value each grafted local's
/// read stands for, by local; only in a body without control flow, and
/// not past a store to a local the tree reads (`can_graft`'s check of the
/// instructions between, :210-240).
///
/// `in_runs`: in a body with control flow too, a local whose assignment
/// and read stand in one straight run of a node list (the grafting works a
/// basic block at a time): terrain fs 4d26's `pointHalfVector`,
/// `pointDotNormalHalf` and `pointSpecularWeight` in its light loop
/// (gm2_terrtex_5, [`order_keys`]'s `substituted`); a local read in a loop
/// and assigned before it keeps its statement (`shine`'s look-up).
pub(super) fn grafted_locals(m: &Module<'_>, n: usize, in_runs: bool) -> [Option<ir::ValueId>; MAX_LOCALS] {
    let mut out = [None; MAX_LOCALS];
    let branches = m.nodes.iter().any(|nd| matches!(nd, Node::If { .. } | Node::Loop { .. }));
    if branches && !in_runs {
        return out;
    }
    /* a value no store reads through any chain is no rvalue of GLSL's IR:
     * a sequence's operand that is not its last is dropped by ast_to_hir
     * unless it has a side effect, before the grafting counts a local's
     * reads (deqp_mixres_hp_seq_vec4's `res = (in0, in2 + in1, in1 + in0)`:
     * `in0` and `in1` are read once each, and their loads stand where
     * `in1 + in0` reads them) */
    let mut used = [0u64; MAX_VALUES / 64];
    for i in (0..n).rev() {
        let op = &m.instrs[i];
        let root = matches!(op, ir::Op::StoreLocal { .. } | ir::Op::StoreOutput { .. } | ir::Op::Discard);
        if root || used[i / 64] >> (i % 64) & 1 != 0 {
            op.for_each_src(|s| {
                let v = s.val.0 as usize;
                if v < MAX_VALUES {
                    used[v / 64] |= 1 << (v % 64);
                }
            });
        }
    }
    let used = |i: usize| used[i / 64] >> (i % 64) & 1 != 0;
    for (l, o) in out.iter_mut().enumerate().take(m.locals.len()) {
        /* a global (a variable declared outside `main`) is never grafted
         * (`entry->is_global`, opt_tree_grafting.cpp:391-395): dEQP's
         * `vec2 out0;` assigned `vec2(in0)` and read once by `isOk(out0,
         * ..)` keeps its assignment's conversions where the statement
         * stands, before the compare's trees (deqp_fcfp16_ivec4_to_vec2:
         * the `S32_TO_F32`s before `abs(b)`'s `FADD.v2f16`) */
        if l < usize::from(m.global_locals) {
            continue;
        }
        /* a matrix local is one GLSL variable, which the front end splits
         * into a local a column (the same name each): each column's read
         * is a read of that one variable, so a matrix whose columns are
         * read is read more than once and is not grafted. Its column
         * assignments (`mat_op_to_vec`) stand where the declaration does
         * (deqp_fclane_mat_cols_sum's `res = v_mat3 + v_coords`: the nine
         * `FADD.f32` of the columns before the first sum of `res[0] +
         * res[1] + res[2]`) */
        let name = m.locals[l].name;
        if !name.is_empty() && m.locals.iter().enumerate().any(|(k, d)| k != l && d.name == name) {
            continue;
        }
        let stores =
            (0..n).filter(|&i| matches!(m.instrs[i], ir::Op::StoreLocal { local, .. } if local.0 as usize == l));
        let loads = (0..n)
            .filter(|&i| used(i) && matches!(m.instrs[i], ir::Op::LoadLocal { local, .. } if local.0 as usize == l));
        let (Some(st), 1, Some(ld), 1) = (stores.clone().next(), stores.count(), loads.clone().next(), loads.count())
        else {
            continue;
        };
        let ir::Op::StoreLocal { src, index: None, write_mask, .. } = m.instrs[st] else { continue };
        if st > ld || !matches!(m.instrs[ld], ir::Op::LoadLocal { index: None, .. }) {
            continue;
        }
        if branches && !one_run(m, st, ld) {
            continue;
        }
        /* a whole assignment, read with the identity swizzle; or one lane
         * of a 2D array's or 3D texture's look-up (`float a =
         * textureLod(vol, p, 0.0).r`, texmore_48: an `ir_swizzle` of the
         * `ir_texture`, one rvalue, grafted as the look-up itself is) */
        /* whole: every lane of the local (its own width; the value's may be
         * the front end's blanket four, gm2_fsarith_1's `vec3 L =
         * normalize(light)` and `float d = max(..)`) */
        let comps = match m.locals.get(l).map(|d| d.ty.comps) {
            Some(c @ 1..=4) if write_mask == (1u8 << c) - 1 => c as usize,
            _ => width_of(m, src.val),
        };
        /* or a scalar local assigned one lane of a varying, an rvalue
         * (`ir_swizzle` of the varying's dereference) grafted as any other
         * (deqp_arith_op_common_clamp_fs_mediump's `in2 = v_in2.y`: its
         * load and conversion stand after the `FMAX` of `in0` and `in1`) */
        let varying_lane = comps == 1
            && write_mask == 1
            && matches!(m.instrs.get(src.val.0 as usize), Some(ir::Op::LoadInput { slot: IoSlot::Varying(_), .. }));
        /* and a vector local assigned a varying's swizzle, the same rvalue
         * (deqp_opform_mul_float_vec4's `in1 = v_in1.wzyx`, read by `in0 *
         * in1` after `in0 = v_in0.z`: the product's tree loads v_in0 first,
         * its conversion before v_in1's load) */
        let varying_swizzle = comps > 1
            && matches!(m.instrs.get(src.val.0 as usize), Some(ir::Op::LoadInput { slot: IoSlot::Varying(_), .. }));
        let whole = write_mask == (1u8 << comps) - 1
            && ((0..comps).all(|c| src.swizzle[c] as usize == c) || varying_lane || varying_swizzle);
        /* (and of a 2D look-up whose lane a later look-up's coordinate
         * reads, TEX_DEPENDENT: gm2_nbshrf_8's `float d = texture2D(m0,
         * ..).x`, read once in `q = vp.xyz + vn * d`, so `vn`'s load and
         * conversion stand before the look-up's coordinate,
         * docs/notes/mali-tex-dependent.md; a 2D texel read by anything
         * else keeps its statement, unmeasured) */
        let texel = write_mask.count_ones() == 1
            && match m.instrs.get(src.val.0 as usize) {
                Some(ir::Op::Tex { dim: ir::TexDim::D2Array | ir::TexDim::D3, .. }) => true,
                Some(ir::Op::Tex { dim: ir::TexDim::D2, shadow: false, proj: false, offset: None, .. }) => {
                    feeds_coord(m, n, ld)
                }
                _ => false,
            };
        if !whole && !texel {
            continue;
        }
        /* the locals the tree reads, none stored in between; a tree of
         * other instructions (a look-up, an indexed read) is not grafted
         * here */
        let mut reads = [false; MAX_LOCALS];
        let mut stack = [0u32; MAX_VALUES];
        let (mut sp, mut ok) = (1, true);
        stack[0] = src.val.0;
        while sp > 0 && ok {
            sp -= 1;
            match m.instrs.get(stack[sp] as usize) {
                Some(ir::Op::Alu(a, srcs)) => {
                    for x in srcs.iter().take(a.arity()) {
                        ok &= sp < stack.len();
                        if ok {
                            stack[sp] = x.val.0;
                            sp += 1;
                        }
                    }
                }
                /* a 2D array's or a 3D texture's look-up (an `ir_texture`,
                 * grafted as any rvalue: case 42's `t` and `f`, whose `tex`
                 * and `txf` stand at the colour's store in
                 * intbig_case42.stderr, after the fetch's coordinates;
                 * texmore_48's `a` and `f`, whose `txl` and `txf` follow the
                 * `texture` the constructor names first) */
                Some(ir::Op::Tex { dim: ir::TexDim::D2Array | ir::TexDim::D3, coord, .. }) => {
                    stack[sp] = coord.val.0;
                    sp += 1;
                }
                /* and a 2D look-up's (gm2_fclane_2's `vec4 c = texture2D(s1,
                 * t1)`, read once in the colour: its `TEX_SINGLE` follows
                 * that of `m`, read twice, so `m`'s handle is pushed first,
                 * FAU `20001800, 20011801`, though the schedule issues `c`'s
                 * look-up first) */
                Some(ir::Op::Tex { dim: ir::TexDim::D2, shadow: false, proj: false, offset: None, coord, .. }) => {
                    stack[sp] = coord.val.0;
                    sp += 1;
                }
                Some(ir::Op::LoadLocal { local, .. }) => match reads.get_mut(local.0 as usize) {
                    Some(r) => *r = true,
                    None => ok = false,
                },
                Some(
                    ir::Op::ConstF32(_) | ir::Op::ConstI32(_) | ir::Op::LoadUniform { .. } | ir::Op::LoadInput { .. },
                ) => {}
                _ => ok = false,
            }
        }
        if !ok {
            continue;
        }
        let clobbered = (st + 1..ld).any(
            |i| matches!(m.instrs[i], ir::Op::StoreLocal { local, .. } if reads.get(local.0 as usize) == Some(&true)),
        );
        /* a `?:` on a run-time condition between them is an `if` (GLSL's
         * `conditional_tmp`, [`order_keys`]), which ends the basic block
         * the grafting stays in (`tree_grafting_basic_block`): measured,
         * intbool_76_boolany's `r`, whose sum stands before `g`'s compares */
        let ternary = (st + 1..ld).any(|i| is_ternary(m, i));
        if !clobbered && !ternary {
            *o = Some(src.val);
        }
    }
    out
}

/// The value of instruction `ld` reaches a later look-up's coordinate,
/// through arithmetic and locals stored and read again ([`grafted_locals`],
/// TEX_DEPENDENT).
pub(super) fn feeds_coord(m: &Module<'_>, n: usize, ld: usize) -> bool {
    let mut reach = [false; MAX_VALUES];
    let mut local = [false; MAX_LOCALS];
    let Some(r) = reach.get_mut(ld) else { return false };
    *r = true;
    let hit = |reach: &[bool; MAX_VALUES], s: &ir::Src| reach.get(s.val.0 as usize).copied().unwrap_or(false);
    for i in ld + 1..n.min(MAX_VALUES) {
        let on = match m.instrs[i] {
            ir::Op::Alu(a, srcs) => srcs.iter().take(ir_arity(a)).any(|s| hit(&reach, s)),
            ir::Op::Tex { coord, .. } if hit(&reach, &coord) => return true,
            ir::Op::StoreLocal { local: l, src, .. } => {
                if hit(&reach, &src) {
                    if let Some(x) = local.get_mut(l.0 as usize) {
                        *x = true;
                    }
                }
                false
            }
            ir::Op::LoadLocal { local: l, .. } => local.get(l.0 as usize).copied().unwrap_or(false),
            _ => false,
        };
        reach[i] = on;
    }
    false
}

/// The operand of product `s` that is the `fneg` of a literal (GLSL's
/// `-2.0`, which the front end keeps as an `fneg`), when the other is not
/// a constant.
pub(super) fn neg_literal(m: &Module<'_>, s: &[ir::Src; 3]) -> Option<usize> {
    let lit = |k: usize| match m.def(s[k].val) {
        Some(ir::Op::Alu(AluOp::Fneg, [c, ..])) => matches!(m.def(c.val), Some(ir::Op::ConstF32(_))),
        _ => false,
    };
    let konst = |k: usize| matches!(m.def(s[k].val), Some(ir::Op::ConstF32(_)));
    match (lit(0), lit(1)) {
        (true, false) if !konst(1) => Some(0),
        (false, true) if !konst(0) => Some(1),
        _ => None,
    }
}

/// IR instruction `i` is a `?:` whose condition is no constant: GLSL's
/// `conditional_tmp`, an `if` before the statement ([`order_keys`]).
/// `s` reads a word of a `bool` / `bvecN` uniform (`LoadUniform`), or its
/// `i2b`.
pub(super) fn bool_uniform32(m: &Module<'_>, s: ir::Src) -> bool {
    let dword_off = match m.def(s.val) {
        Some(ir::Op::LoadUniform { dword_off, .. }) => dword_off,
        Some(ir::Op::Alu(AluOp::I2b, x)) => match m.def(x[0].val) {
            Some(ir::Op::LoadUniform { dword_off, .. }) => dword_off,
            _ => return false,
        },
        _ => return false,
    };
    m.uniforms.iter().any(|u| {
        *dword_off >= u.dword_off
            && *dword_off < u.dword_off + u.dwords.max(1)
            && matches!(u.gl_type as u32, GL_BOOL | GL_BOOL_VEC2 | GL_BOOL_VEC3 | GL_BOOL_VEC4)
    })
}

pub(super) fn is_ternary(m: &Module<'_>, i: usize) -> bool {
    matches!(m.instrs.get(i), Some(ir::Op::Alu(AluOp::Bcsel, s)) if !matches!(m.def(s[0].val), Some(ir::Op::ConstBool(_))) && !super::ffwd_pow::ffwd_ir(m, s))
}

/// `s` is a read of a local GLSL's `opt_tree_grafting` leaves in place
/// ([`grafted_locals`]): the value it stands for is another expression
/// tree of GLSL IR, so its rules saw the two apart and NIR's see them
/// together.
/// `grafted` is the module's [`grafted_locals`] ([`Fs::grafted`]).
pub(super) fn kept_local(m: &Module<'_>, grafted: &[Option<ir::ValueId>], s: ir::Src) -> bool {
    match m.def(s.val) {
        Some(ir::Op::LoadLocal { local, index: None, .. }) => {
            grafted.get(local.0 as usize).is_some_and(|g| g.is_none())
        }
        _ => false,
    }
}

/// IR value `id` (an ES 1.00 gl_FragCoord read) is read only by stores to
/// locals the precision table holds highp ([`Module::local_prec_of`]):
/// glmark2's `highp vec2 FragCoord = gl_FragCoord.xy` of the conditionals,
/// function and loop scenes. GLSL's lower_precision narrows no bare
/// dereference (`handle_rvalue`, lower_precision.cpp:835-843), so Mesa's
/// local takes the fp32 read. A read any other instruction takes stays the
/// mediump one ([`Fs::frag_coord16`]); a local of no known class is
/// refused ([`super::super::nir::local_class_of`]).
pub(super) fn highp_copy(m: &Module<'_>, id: u32) -> Result<bool, MaliError> {
    let mut users = 0usize;
    let mut highp = true;
    for op in m.instrs.iter() {
        let mut reads = false;
        op.for_each_src(|s| reads |= s.val.0 == id);
        if !reads {
            continue;
        }
        users += 1;
        highp &= match *op {
            ir::Op::StoreLocal { local, index: None, .. } => {
                super::super::nir::local_class_of(m, local)? == ir::Prec::High
            }
            _ => false,
        };
    }
    Ok(users > 0 && highp)
}

/// Every local the mediump ES 1.00 shader declares highp
/// ([`FsPrecision::highp_locals`]) is a copy of gl_FragCoord: each store to
/// it stores a read [`highp_copy`] gives to highp locals alone. Any other
/// highp local has no reference (the shader is mixed).
pub(super) fn highp_locals_copy(
    m: &Module<'_>,
    prec: &FsPrecision,
    vals: &[[Val; 4]],
    live: &[bool],
    island: &dyn Fn(Val) -> bool,
) -> Result<bool, MaliError> {
    let named = |h: u64| prec.highp_locals.contains(&h) && h != 0;
    for (l, _) in m.locals.iter().enumerate().filter(|(_, d)| named(super::super::name_hash(d.name))) {
        if folded_counter(m, l, vals) || fne_copy(m, l) {
            continue;
        }
        let mut stores = 0usize;
        for (id, op) in m.instrs.iter().enumerate() {
            let ir::Op::StoreLocal { local, src, write_mask, .. } = *op else { continue };
            if local.0 as usize != l {
                continue;
            }
            stores += 1;
            /* a store the walk did not see ([`ir_live`]: one a later store
             * replaces, deqp_mixprec2_seq_side's `highp float in0 =
             * v_in0.z`) holds no value */
            if live.get(id) == Some(&false) {
                continue;
            }
            /* or it holds a highp varying's island ([`Fs::hp32`]) and
             * constants: fp32 values the walk keeps fp32 until a mediump
             * variable takes them (deqp_fclane_op_pair_yz's `highp vec2
             * in0 = v_in0.wy` and `res = degrees(in0)`) */
            let lanes = (0..4).filter(|&i| write_mask & (1 << i) != 0);
            if lanes.clone().count() > 0
                && lanes.clone().all(|i| {
                    let v = vals.get(src.val.0 as usize).map_or(Val::Undef, |v| v[src.swizzle[i] as usize & 3]);
                    matches!(v, Val::Const(_)) || island(v)
                })
            {
                continue;
            }
            if !matches!(m.def(src.val), Some(ir::Op::LoadInput { slot: IoSlot::FragCoord, .. }))
                || !highp_copy(m, src.val.0)?
            {
                return Ok(false);
            }
        }
        if stores == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Highp local `l` copies varyings' lanes that only float `!=` compares
/// read: every store to it stores a varying's load, and every read of it
/// is an `fne` operand. Mesa compares the varyings' fp32 words at either
/// precision (the walk's `Fne` arm), so no fp32 value meets a mediump one
/// (deqp_arith_op_binary_not_equal_fs_highp's `highp float in0 = v_in0.z`
/// and op_float_notequal_fs_highp: the mediump shapes' words).
pub(super) fn fne_copy(m: &Module<'_>, l: usize) -> bool {
    let mut stores = 0usize;
    let mut loads = [0u64; MAX_VALUES / 64];
    for (id, op) in m.instrs.iter().enumerate().take(MAX_VALUES) {
        match *op {
            ir::Op::StoreLocal { local, index, src, .. } if local.0 as usize == l => {
                let varying = matches!(m.def(src.val), Some(ir::Op::LoadInput { slot: IoSlot::Varying(_), .. }));
                if index.is_some() || !varying {
                    return false;
                }
                stores += 1;
            }
            ir::Op::LoadLocal { local, index: None, .. } if local.0 as usize == l => loads[id / 64] |= 1 << (id % 64),
            ir::Op::LoadLocal { local, .. } if local.0 as usize == l => return false,
            _ => {}
        }
    }
    let is_load = |v: ir::ValueId| (v.0 as usize) < MAX_VALUES && loads[v.0 as usize / 64] >> (v.0 % 64) & 1 != 0;
    let readers_fne = m.instrs.iter().all(|op| {
        let mut reads = false;
        op.for_each_src(|s| reads |= is_load(s.val));
        !reads || matches!(op, ir::Op::Alu(AluOp::Fne, _))
    });
    stores > 0 && readers_fne
}

/// Highp local `l` is a loop counter the walk folded away: every value it
/// holds is computed from constants and its own reads alone, its reads are
/// read only by that arithmetic, its stores and float compares, and the
/// walk made each of those values a constant (the loop unrolled, its test
/// folded). Mesa's unrolled loop leaves no instruction of it, so no fp32
/// value meets the mediump ones (deqp_constop_loops_while_basic_highp_float_fs,
/// byte-equal to the mediump counter's `loops_for_basic_mediump_float_fs`).
pub(super) fn folded_counter(m: &Module<'_>, l: usize, vals: &[[Val; 4]]) -> bool {
    let n = m.instrs.len();
    /* the counter's values, in program order (a source comes first) */
    let mut set = [0u64; MAX_VALUES / 64];
    let has = |set: &[u64], v: ir::ValueId| (v.0 as usize) < n && set[v.0 as usize / 64] >> (v.0 % 64) & 1 != 0;
    let konst = |v: ir::ValueId| matches!(m.def(v), Some(ir::Op::ConstF32(_)));
    let mut stores = 0usize;
    for (id, op) in m.instrs.iter().enumerate().take(MAX_VALUES) {
        let mine = match *op {
            ir::Op::LoadLocal { local, index: None, .. } => local.0 as usize == l,
            ir::Op::Alu(a, s) if !matches!(a, AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne) => {
                let srcs = &s[..a.arity()];
                srcs.iter().any(|x| has(&set, x.val)) && srcs.iter().all(|x| has(&set, x.val) || konst(x.val))
            }
            _ => false,
        };
        if mine {
            set[id / 64] |= 1 << (id % 64);
        }
    }
    for op in m.instrs.iter() {
        let mut reads = false;
        op.for_each_src(|s| reads |= has(&set, s.val));
        let ok = match *op {
            ir::Op::StoreLocal { local, index: None, src, .. } if local.0 as usize == l => {
                stores += 1;
                has(&set, src.val) || konst(src.val)
            }
            ir::Op::StoreLocal { local, .. } if local.0 as usize == l => false,
            _ if !reads => true,
            ir::Op::Alu(AluOp::Flt | AluOp::Fle | AluOp::Feq | AluOp::Fne, s) => {
                s[..2].iter().all(|x| has(&set, x.val) || konst(x.val))
            }
            ir::Op::Alu(..) | ir::Op::LoadLocal { .. } => true,
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    let folded = (0..n.min(MAX_VALUES))
        .filter(|&id| has(&set, ir::ValueId(id as u32)))
        .all(|id| vals.get(id).is_some_and(|w| w.iter().all(|v| matches!(v, Val::Const(_) | Val::Undef))));
    stores > 0 && folded
}

/// A local read in the argument of a call whose body reads its parameter
/// more than once ([`order_keys`]'s `params`: `normalize(e)`, the front
/// end's `e * frsq(dot(e, e))`) keeps its own statement: Mesa grafts no
/// assignment into that argument, though it does into an operator's
/// (`abs`, `max`, `dot`). Measured on Mesa 26.2.1's drm-shim: gm2_bumph_2
/// and _3's `normalize(v_n - 13.0 * dx * v_t - 13.0 * dy * v_b)`, whose
/// three look-ups and two differences all stand before `v_n`'s conversion,
/// where gm2_bumph_1's same sum written to the colour has `v_n`'s
/// conversion before the second look-up (docs/notes/mali-tex-multi.md
/// section 6). Only a local whose tree makes a look-up: the others'
/// places under such an argument are not measured.
fn call_argument_locals(m: &Module<'_>, n: usize, grafted: &mut [Option<ir::ValueId>; MAX_LOCALS]) {
    let looks_up = |root: ir::ValueId| {
        let mut stack = [0u32; 64];
        let (mut sp, mut found) = (1, false);
        stack[0] = root.0;
        while sp > 0 && !found {
            sp -= 1;
            match m.instrs.get(stack[sp] as usize) {
                Some(ir::Op::Tex { .. }) => found = true,
                Some(ir::Op::Alu(a, srcs)) => {
                    for x in srcs.iter().take(ir_arity(*a)) {
                        if sp < stack.len() {
                            stack[sp] = x.val.0;
                            sp += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        found
    };
    for i in 0..n {
        let ir::Op::Alu(a, s) = m.instrs[i] else { continue };
        let k = ir_arity(a);
        let twice = (0..k).any(|p| (p + 1..k).any(|q| s[p].val == s[q].val));
        if !twice || !matches!(m.instrs.get(s[0].val.0 as usize), Some(ir::Op::Alu(..))) {
            continue;
        }
        let mut stack = [0u32; 64];
        let mut sp = 1;
        stack[0] = s[0].val.0;
        while sp > 0 {
            sp -= 1;
            match m.instrs.get(stack[sp] as usize) {
                Some(ir::Op::Alu(a, srcs)) => {
                    for x in srcs.iter().take(ir_arity(*a)) {
                        if sp < stack.len() {
                            stack[sp] = x.val.0;
                            sp += 1;
                        }
                    }
                }
                Some(ir::Op::LoadLocal { local, index: None, .. }) => {
                    if let Some(g) = grafted.get_mut(local.0 as usize) {
                        if g.is_some_and(looks_up) {
                            *g = None;
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// GLSL IR's copy propagation (`opt_copy_propagation_elements`, a basic
/// block at a time) and dead code: varying load `i` stored whole into a
/// local (`gl_FragColor = d;`) whose next read in the same straight run
/// takes it, the local then stored whole again before any other read, has
/// that read rewritten to a read of the varying and its own store dropped.
/// So the varying's load, and Mesa's `f2fmp` of it, stand at that read:
/// the read's instruction, or None when the shape is another
/// (deqp_vrinflow_basic30's `gl_FragColor = d; gl_FragColor =
/// (gl_FragColor) * vec4(float(0.25), float(c), b, a);`: the constructor's
/// temporary reads `a` before the product reads `d`, `f2f16 %2.z` of `a`
/// before `f2f16 %2.xy` of `d` in the drm-shim's NIR).
pub(super) fn copied_read(m: &Module<'_>, n: usize, i: usize) -> Option<usize> {
    let comps = match m.instrs.get(i) {
        Some(&ir::Op::LoadInput { slot: IoSlot::Varying(_), comps }) => comps,
        _ => return None,
    };
    let mut users = (0..n).filter(|&u| {
        let mut hit = false;
        m.instrs[u].for_each_src(|s| hit |= s.val.0 as usize == i);
        hit
    });
    let (Some(st), None) = (users.next(), users.next()) else { return None };
    let full = (1u8 << comps) - 1;
    let ir::Op::StoreLocal { local, index: None, src, write_mask } = m.instrs[st] else { return None };
    if write_mask != full || src.val.0 as usize != i || (0..comps as usize).any(|c| src.swizzle[c] as usize != c) {
        return None;
    }
    let touches = |u: usize| match m.instrs[u] {
        ir::Op::StoreLocal { local: l, .. } | ir::Op::LoadLocal { local: l, .. } => l == local,
        _ => false,
    };
    let mut after = (st + 1..n).filter(|&u| touches(u));
    let (Some(rd), Some(w)) = (after.next(), after.next()) else { return None };
    let read = matches!(m.instrs[rd], ir::Op::LoadLocal { index: None, comps: c, .. } if c == comps);
    let kill = matches!(m.instrs[w], ir::Op::StoreLocal { index: None, write_mask, .. } if write_mask == full);
    (read && kill && one_run(m, st, rd)).then_some(rd)
}
