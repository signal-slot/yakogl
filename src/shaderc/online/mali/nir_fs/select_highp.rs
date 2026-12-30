// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The highp selection ([`select_highp`]) and the blend.

use super::*;

/// The fragment program of a highp shader `f` ([`walk`], [`layout`]) into
/// `p`: the late fusion and rules of the vertex stage on its fp32 nodes
/// (nir.rs `fuse`, `late_rules`), each load where its first read stands and
/// each node where its IR operation does, as its fp32 row, then the
/// colour's conversions ([`Word`]), ATEST on the alpha and BLEND.
pub fn select_highp(p: &mut Prog<'_>, f: &mut Fs<'_>, ubo: &UboLayout, scratch: &Arena<'_>) -> Result<(), MaliError> {
    let oom = |_| MaliError::OutOfScratch;
    let defect = MaliError::Defect(Defect::IrIndex);
    dot_forms(f)?;
    *f.ubo = *ubo;
    let lit = multi16(f) && lit_taps(f);
    if lit {
        lit_lanes16(f)?;
    }
    let mut c = f.colour.ok_or(MaliError::NoColour)?;
    let store0 = f.nir.n;
    /* the colour's stores, then the further targets': the fusion counts
     * them as uses */
    for (out, lanes) in core::iter::once((0, c)).chain(targets(f)) {
        for (k, v) in lanes.iter().enumerate() {
            let st = NirNode {
                kind: Kind::Store { out, word: k as u8 },
                src: [*v, Val::Undef, Val::Undef],
                bits: 32,
                width: 1,
            };
            f.nir.push_node(st)?;
        }
    }
    let first = f.nir.n;
    b2f_products(&mut f.nir);
    /* the GL front end's loop then `bi_optimize_loop` (bifrost_nir.c:
     * 202-281): DCE, then the `if`s whose sides and phis died go
     * (`nir_opt_dead_cf`), then the small ones become selects
     * (`nir_opt_peephole_select` at the front end's limit with uniform
     * reads allowed, then at bifrost's with them refused; counted on the
     * unfused graph as NIR counts them); the late fusion follows. An
     * unrolled loop's guards the front end's call leaves are inverted
     * before bifrost's ([`nir::Nir::inverted_guards`]); once the blocks
     * merged, the selects of constants fold and equal compares are one */
    nir::dce(&mut f.nir, None);
    f.nir.dead_cf();
    if guarded16(f) && !read16(f) {
        ladder_forms(f)?;
    }
    if kept16(f) && !loop16(f) {
        branch_forms(f)?;
        revector_coords(f)?;
    }
    /* a chain of look-ups through `refract()` (gm2_refrtex_*) */
    let chain = multi16(f) && coord_chain(f);
    if chain {
        pair_chain(f)?;
        nir::dce(&mut f.nir, None);
        chain_forms(f)?;
    } else if multi16(f) {
        tilt_steps(f)?;
        if lit_taps(f) {
            graft_order(f);
            lit_pow32(f)?;
        }
        pair_coords(f)?;
        nir::dce(&mut f.nir, None);
        colour_products(f);
        pair_built(f)?;
        pow16(f)?;
        multi_forms(f)?;
    }
    let mut inots = f.nir.inverted_guards();
    f.nir.invert_ladder(&mut inots, read16(f))?;
    let groups = f.uni_vec16.then_some((&*f.origin, &*f.pass));
    f.nir.peephole_select(nir::PEEPHOLE_LIMIT_GL, !f.uni_read16, &inots, groups);
    f.nir.invert_guards(&inots)?;
    f.nir.peephole_select(nir::PEEPHOLE_LIMIT, false, &[false; nir::MAX_IFS], None);
    /* a `textureSize`'s null test kept as a branch (its side loads the
     * depth or the layer count, [`Fs::tex_size`]) in a mediump shader: no
     * reference (texmore_46 and texmore_48 are highp) */
    if !f.prec.highp && f.nir.live_ifs().any(|r| r.inot) {
        return Err(MaliError::TexKind);
    }
    /* a guarded pass too large for the peephole stays a branch (femtovg's
     * filter_image) */
    f.nir.lay_out_inverted_guards();
    f.nir.fold_const_selects();
    f.nir.cse_compares();
    nir::dce(&mut f.nir, None);
    /* a mediump ladder's fp16 lanes pair in bifrost's optimisation loop,
     * before the late rules (bifrost_nir.c:228-229, 335-344); so do a
     * mediump shader's with kept branches ([`kept16`]: the two `if`s'
     * compares of cflow_148_texbranch, and its guards' two by two) */
    let ladder = guarded16(f) || kept16(f);
    /* so do the compares a mediump `any` / `all` reduces ([`masks16`]:
     * intbool_76_boolany's `greaterThan` of a vec4, two `FCMP_OR.v2f16`) */
    /* and the fp16 operations on converted varying lanes of a colour of
     * booleans ([`bool_colour`], [`convert_inputs16`]: deqp_intval_reslib_
     * float_fs's `isOk` of a vec4, each operation one `.v2f16` of two lanes) */
    let masks = masks16(f) || inputs16(f);
    let bools = super::fselect::fselect_bools(f);
    let pairs16 = ladder || masks;
    /* the link's move of the compares, made before the pairing when it
     * places kept `inot`s ([`sink_kept_inots`]) */
    let mut linked = false;
    if pairs16 {
        let before: [Val; 4] = core::array::from_fn(|k| f.nir.nodes[store0 + k].src[0]);
        linked = sink_kept_inots(f, scratch)?;
        if !linked && (beside16(f) || lanes_mask_colour(f)) {
            let ints = int_colour16(f);
            nir::move_compares(&mut f.nir, scratch, ints)?;
            linked = true;
        }
        vectorize16(f)?;
        if multi16(f) {
            pair_scaled(f)?;
        }
        if inputs16(f) {
            fold_fge_and16(f)?;
        }
        if f.uni_vec16 {
            pair_phis16(f)?;
        }
        /* a colour lane the pairing moved to its pair's high half, as the
         * stores' sources moved (`vec3(not(bvec3))`'s `float(b)` lanes, one
         * two-lane `B2f.16`; deqp_irindex4_u2_*: `FCMP_OR.v2f16.ge.f1 r0,
         * 0x0, r0^, 0x0`, the colour's words its halves): the one-lane node
         * left behind has no value */
        for (k, x) in c.iter_mut().enumerate() {
            let now = f.nir.nodes[store0 + k].src[0];
            if now != before[k] && *x == before[k] {
                *x = now;
            }
        }
    }
    /* an unrolled pass's fp16 product that found no other lane to pair
     * with: where Mesa schedules the passes' sums against the compares
     * then is not measured, and ours differs (`ceil(u_k.z * 3.0)` and
     * `ceil(3.0 * u_k.x)` leave `u_k.y * 2.0` alone, case 70's loop with
     * `acc * 3.0` leaves each pass's `k * 1.5`; tools/mali/testdata/
     * deadloop_*): only pairs are, cflow_71_deadloop's. A loop unrolled
     * by the array it reads ([`read16`]) fuses its lone products into the
     * passes' sums (deqp_loops2_fs_idx_tmp_float_dldl's `FMA.v2f16` chain) */
    if guarded16(f)
        && !read16(f)
        && f.nir.order[..f.nir.len].iter().any(|&id| {
            matches!(f.nir.nodes[id as usize], NirNode { kind: Kind::Alu(Alu::Fmul), bits: 16, width: 1, .. })
        })
    {
        return Err(MaliError::GuardMediump);
    }
    if member_chain(f) {
        pair_members16(f)?;
    }
    nir::fuse(&mut f.nir);
    nir::dot_addend(&mut f.nir)?;
    nir::late_rules(&mut f.nir);
    if lit {
        lit_chain16(f);
    }
    /* TEX_MULTI's colour lanes as the pairing left them (its stores'
     * sources: a lane paired is the pair's half); and those of a loop
     * unrolled by the array it reads, whose ladder's selects pair
     * ([`read16`]) */
    if multi16(f) || read16(f) {
        for (k, x) in c.iter_mut().enumerate() {
            *x = f.nir.nodes[store0 + k].src[0];
        }
    }
    if pairs16 {
        late_rules16(f);
    }
    nir::bcsel_fadd(&mut f.nir)?;
    if ladder {
        nir::bcsel_fadd16(&mut f.nir, scratch)?;
    }
    nir::dce(&mut f.nir, None);
    /* the ladder is one block now: its compares move to their selects */
    /* and on a colour of integers' floats ([`int_colour16`]), whose `vec2`s
     * are copies the pass moves; twice, the link's run then the compile's
     * (nir.rs [`nir::move_compares`]) */
    let ints = int_colour16(f) || super::fselect::fselect_ints(f) || bools;
    if (ladder && f.nir.live_ifs().next().is_none()) || masks || ints {
        if !linked {
            nir::move_compares(&mut f.nir, scratch, ints)?;
        }
        nir::move_compares_late(&mut f.nir, scratch, ints)?;
        resized_and_order(f);
    }
    if bool_colour(f) {
        word_not_order(f)?;
    }
    clamp_forms(&f.nir)?;
    shrink_uniforms(f);
    /* an fneg the fusion made stands where its ffma does, a select
     * `bcsel_fadd` made where its fadd does: each before the node after it */
    for k in (0..f.nir.len).rev() {
        let id = f.nir.order[k] as usize;
        if id >= first {
            let next = f.nir.order[..f.nir.len].get(k + 1).copied().ok_or(defect)?;
            f.origin[id] = f.origin[next as usize];
        }
    }
    /* events: (block, key, what, its index): a phi (first in its block), a
     * load, the look-up, a node; the nodes of one place in their program
     * order; then, at a block's end, the compare its `if` tests and, after
     * it, a load no node of the block reads. A block's events are emitted
     * together, the blocks in layout order (`emit_cf_list`), each `if`'s
     * branch and jump at its blocks' ends ([`end_block`]) */
    const PHI: u8 = 0;
    const LOAD: u8 = 1;
    const TEX: u8 = 2;
    const UBO: u8 = 3;
    const NODE: u8 = 4;
    const COND: u8 = 5;
    const TAIL_LOAD: u8 = 6;
    const OFFSET: u8 = 7;
    let events = scratch
        .alloc_filled(MAX_VARYINGS + MAX_NODES + MAX_LOOK_UPS + 2 * MAX_UBO_READS, (0u8, 0u32, 0u8, 0u16))
        .map_err(oom)?;
    /* the BIR blocks mirror the graph's, with each live `if`'s edges in
     * `emit_if`'s order; a block nothing refers to after the flattening is
     * dead (`merge_block` left it empty) */
    for _ in 1..f.nir.nblocks {
        p.new_block()?;
    }
    for b in 1..f.nir.nblocks {
        let referenced = f
            .nir
            .live_ifs()
            .any(|r| [r.before, r.then_first, r.then_last, r.else_first, r.else_last, r.after].contains(&b))
            || f.nir.loops[..f.nir.nloops].iter().any(|r| [r.pre, r.header, r.latch, r.exit].contains(&b))
            || f.nir.order[..f.nir.len].iter().any(|&id| f.nir.block[id as usize] == b);
        p.blocks[b as usize].dead = !referenced;
    }
    /* the edges in the order Mesa adds them: each region's as it is closed
     * (an inner one first). A side that ends in a `break` enters the
     * loop's exit, not the join (`unconditional_jumps` culls the edge
     * `emit_if` adds after it, bi_block_add_successor); a kept loop's are
     * the block before it into the header, then the latch's back edge */
    for seq in 0..f.nir.nseq {
        if let Some(r) = f.nir.ifs[..f.nir.nifs].iter().find(|r| r.live && r.seq == seq) {
            match r.brk {
                Some(lp) => p.add_successor(r.then_last, f.nir.loops[lp as usize].exit)?,
                None => p.add_successor(r.then_last, r.after)?,
            }
            p.add_successor(r.else_last, r.after)?;
            p.add_successor(r.before, r.else_first)?;
            p.add_successor(r.before, r.then_first)?;
        }
        if let Some(r) = f.nir.loops[..f.nir.nloops].iter().find(|r| r.seq == seq) {
            p.add_successor(r.pre, r.header)?;
            p.add_successor(r.latch, r.header)?;
        }
    }
    /* a load's block: the nearest one dominating every reader's
     * (`nir_opt_sink` with `nir_move_load_input`, bifrost_nir.c:380), and
     * whether a reader stands in that block. One without goes to the
     * block's end, after the compare its `if` tests: the link-time move
     * (bifrost_nir.c:886-890, without `nir_move_load_input`) puts the
     * compare, the `if`'s condition, at the tail, then the compile-time
     * move (:381, with it) moves the load, which no instruction of its
     * block reads, to the tail past the compare (nir_opt_move.c:109-121).
     * The scheduler then takes the compare first among the heads (its
     * delta 0, the first head in instruction order) and so lays it out
     * last: `LD_VAR_BUF_IMM`, `FCMP_OR`, `BRANCHZ`. Measured:
     * fvg_fill_color_glyph_nodiscard.expect.json (the `.v4` load read
     * only inside the `if` and after it) */
    let mut load_block = [0u8; MAX_VARYINGS];
    let mut load_local = [false; MAX_VARYINGS];
    let mut hoisted = [false; MAX_VARYINGS];
    for (k, lb) in load_block.iter_mut().enumerate().take(f.nvar) {
        let mut block: Option<u8> = None;
        let mut readers = 0u32;
        let mut def: Option<u8> = None;
        for &id in &f.nir.order[..f.nir.len] {
            let nd = f.nir.nodes[id as usize];
            let arity = match nd.kind {
                /* a two-lane `f2f16` reads both sources ([`move_loads`]) */
                Kind::Alu(Alu::F2f16) if nd.width == 2 => 2,
                Kind::Alu(op) => op.arity(),
                Kind::Phi => 2,
                Kind::Tex => 3,
                Kind::Store { .. } | Kind::Discard => 1,
                _ => 0,
            };
            /* a loop header's phi reads its sources at the end of the
             * pre-header and of the latch: a varying lane the loop carries
             * from its entry (`vec4 c = v; for (..) c = c * v;`, highp) is
             * loaded before the loop (deqp_loops3_fs_for_highp_40's
             * `LD_VAR_BUF_IMM` then the four `MOV.i32` of the phis' copies) */
            let header = match nd.kind {
                Kind::Phi => f.nir.loops[..f.nir.nloops].iter().find(|r| r.header == f.nir.block[id as usize]),
                _ => None,
            };
            for (s, v) in nd.src[..arity].iter().enumerate() {
                if load_lane(f, *v)?.is_some_and(|(u, j, _)| !u && j as usize == k) {
                    let b = match header {
                        Some(r) if s == 0 => r.pre,
                        Some(r) => r.latch,
                        None => f.nir.block[id as usize],
                    };
                    block = Some(block.map_or(b, |x| f.nir.lca(x, b)));
                    readers |= 1 << (b & 31);
                    if let Val::Lane(n, _) = *v {
                        if matches!(f.nir.nodes[n as usize].kind, Kind::Input { .. }) {
                            def = Some(f.nir.block[n as usize]);
                        }
                    }
                }
            }
        }
        /* and never into a kept loop the load's own block is outside of
         * (nir_opt_sink.c `adjust_block_for_loops`): a varying copied to a
         * local before the loop and read only in it is loaded at the
         * pre-header's tail (deqp_hpcounter_fs_for_dyn_basic_highp_float's
         * `highp float one = v_one`: `LD_VAR_BUF_IMM ... index:0x10` after
         * the `V2F32_TO_V2F16`s of `v_coords`, before the loop) */
        if let (Some(mut b), Some(d)) = (block, def) {
            let within = |r: &nir::LoopRegion, x: u8| f.nir.dominates(r.header, x) && !f.nir.dominates(r.exit, x);
            while let Some(r) = f.nir.loops[..f.nir.nloops].iter().find(|r| within(r, b) && !within(r, d)) {
                b = r.pre;
                hoisted[k] = true;
            }
            block = Some(b);
        }
        *lb = block.unwrap_or(0);
        load_local[k] = readers & (1 << (*lb & 31)) != 0;
    }
    /* `nir_opt_move`'s `nir_move_copies` puts a `vec2` of fp16 halves
     * right before its first user, not merely among the nodes of that
     * user's key ([`int_colour16`]'s `moved_key` below): of the two
     * `FMA.v2f16` one IR subtraction makes, the `MKVEC.v2i16` the second
     * reads stands between them (deqp_fs16const_scalar_conversion_
     * fragment_40: the first's two constants are pushed before the
     * vector's, `u3.w0`, `u3.w1`, then `u4.w0`) */
    /* On the converted inputs' route, so does the `vec2` of two lanes'
     * conversions that an fp16 compare [`vectorize16`] paired reads, made
     * right before the compare, which [`reduction_order`] then moved to
     * its `all`'s place: deqp_boolpix_d1_conv_bvec3_float_to_ivec4_fs's
     * `MKVEC.v2i16 r1, r1^.h0, r2^.h0` of `bvec3(v_in0).xy` right before
     * `FCMP_OR.v2f16.ne.m1 r1, r1^`, after lane z's compare chain */
    let all_vec2 = int_inputs16(f) || super::fselect::fselect16(f);
    if all_vec2 || inputs16(f) {
        /* the pass walks the block backwards: the last `vec2` first, each
         * one moved once */
        for k in (0..f.nir.len).rev() {
            let id = f.nir.order[k];
            let nd = f.nir.nodes[id as usize];
            if nd.kind != Kind::Alu(Alu::Vec2) || nd.bits != 16 {
                continue;
            }
            let Some(u) = f.nir.uses(id).next().map(|(u, _)| u) else { continue };
            if !all_vec2 && !matches!(f.nir.nodes[u as usize].kind, Kind::Alu(Alu::Fcmp(_))) {
                continue;
            }
            let Some(at) = f.nir.order[..f.nir.len].iter().position(|&x| x == u) else { continue };
            if at > k + 1 && f.nir.block[u as usize] == f.nir.block[id as usize] {
                f.nir.order.copy_within(k + 1..at, k);
                f.nir.order[at - 1] = id;
            }
        }
    }
    /* the condition a block's live `if` tests, and its key */
    let cond_of = |b: u8| -> Option<u16> {
        f.nir.live_ifs().find(|r| r.before == b).and_then(|r| match r.cond {
            Val::Lane(n, _) => Some(n),
            _ => None,
        })
    };
    /* a load only the colour's conversions read stands right before the
     * first of them: `nir_opt_move` (bifrost_nir.c:375-381) moves a
     * load_input to its first use, here the f2f16 `nir_lower_mediump_io`
     * puts at the store (measured: s4_fragcoord.expect.json's
     * `LD_VAR_BUF_IMM` after gl_FragCoord's two conversions) */
    let mut deferred = [false; MAX_VARYINGS];
    for (k, d) in deferred.iter_mut().enumerate().take(f.nvar) {
        let mut read = false;
        for &id in &f.nir.order[..f.nir.len] {
            let nd = f.nir.nodes[id as usize];
            let arity = match nd.kind {
                /* a two-lane `f2f16` reads both sources ([`move_loads`]):
                 * a load only its second lane reads is no deferred one
                 * (deqp_highpfs_l3_mat3_to_mat2_fs's `mat2(in0)`, the
                 * column's x and y in two compacted loads) */
                Kind::Alu(Alu::F2f16) if nd.width == 2 => 2,
                Kind::Alu(op) => op.arity(),
                Kind::Phi => 2,
                Kind::Tex => 3,
                Kind::Discard => 1,
                _ => continue,
            };
            for v in &nd.src[..arity] {
                read |= load_lane(f, *v)?.is_some_and(|(u, j, _)| !u && j as usize == k);
            }
        }
        *d = !read && !f.live_look_ups().any(|(_, t)| t.load.map(usize::from) == Some(k));
    }
    /* `nir_opt_move` with `nir_move_comparisons` (bifrost_nir.c:376-381):
     * a comparison stands right before its first user (the `bcsel` a
     * flattened `if` left, or a `b2f`); one the `if` itself reads keeps
     * its place, before the branch */
    /* A `b2i32` is a copy to that pass (nir_opt_sink.c:72, `nir_move_copies`)
     * and moves to its first user too: on a colour of booleans over
     * converted varying lanes ([`bool_colour`]), deqp_intval_reslib_mixed_fs's
     * `CSEL.u32.eq` right before the compare that reads it. The pass walks
     * the block backwards, so a user that moved has moved already: the
     * compare that `b2i32` reads follows it to the new place
     * (reslib_mixed_fs's `FCMP_OR.v2f16.ne` after the `ICMP_AND`) */
    let copies = inputs16(f) || int_colour16(f) || super::fselect::fselect_ints(f);
    fn moved_key(f: &Fs<'_>, id: usize, copies: bool, depth: u8) -> u32 {
        let own = f.keys[f.origin[id] as usize];
        let movable = match f.nir.nodes[id].kind {
            Kind::Alu(Alu::Fcmp(_) | Alu::Icmp(_)) => true,
            Kind::Alu(Alu::B2i) => copies && f.nir.nodes[id].bits == 32,
            /* a `vec2` of fp16 halves ([`int_colour16`]: right before the
             * `FMA.v2f16` that reads it) */
            Kind::Alu(Alu::Vec2) => copies && f.nir.nodes[id].bits == 16,
            _ => false,
        };
        if !movable || depth > 8 {
            return own;
        }
        f.nir.uses(id as u16).map(|(u, _)| moved_key(f, u as usize, copies, depth + 1)).min().unwrap_or(own)
    }
    let key_of = |id: usize| -> u32 { moved_key(f, id, copies, 0) };
    let mut ne = 0;
    for (k, v) in f.varyings[..f.nvar].iter().enumerate() {
        if deferred[k] {
            continue;
        }
        let b = load_block[k];
        events[ne] = match cond_of(b) {
            Some(c) if !load_local[k] => (b, key_of(c as usize), TAIL_LOAD, k as u16),
            /* a load kept out of a loop (`adjust_block_for_loops`, above)
             * that no instruction of its block reads: `nir_opt_move` puts
             * it at the block's end (nir_opt_move.c:109-121), after the
             * pre-header's conversions */
            _ if hoisted[k] && !load_local[k] => (b, u32::MAX, TAIL_LOAD, k as u16),
            /* a slot that holds a matrix varying's lanes stands before
             * every other load and every node, in the slots' order, before
             * `nir_opt_move` sinks each load to its first reader
             * ([`move_loads`]): GLSL's link unpacks a matrix varying where
             * `main` starts (`lower_packed_varyings`), so of two loads one
             * instruction reads first the matrix's ends last. Measured:
             * deqp_fclane_mat_vec_lanes's `v_coords * v_mat2` loads
             * `v_coords` (index 0x10) before the matrix (0x0), though the
             * matrix is read second; deqp_fclane_mat_cols_sum's `v_mat3 +
             * v_coords` the slot of `v_coords` and the last column's z
             * (0x20), then 0x0, and 0x10 before the fifth sum. Any other
             * load stands at its first read (varyorder_rev) */
            _ if matrix_slot(f, v.location) => (b, u32::from(v.offset), LOAD, k as u16),
            _ => (b, v.key(), LOAD, k as u16),
        };
        ne += 1;
    }
    /* a cube's look-up reads the descriptor nodes its IR instruction made
     * ([`nir::Nir::cube_desc`]): it stands among them, in program order */
    let cube = f.live_look_ups().any(|(_, t)| t.cube.is_some());
    if cube && f.live_look_ups().count() > 1 {
        return Err(MaliError::TexCount);
    }
    /* so does a 2D array's, after the conversions of its coordinate made
     * where it stands (case 42's `F16_TO_F32` of the layer) */
    let inline = cube || f.live_look_ups().any(|(_, t)| t.array) || multi16(f);
    /* and a look-up of an unrolled pass, among the pass's nodes, which all
     * stand where the loop's last instruction does ([`walk_loop`]) */
    let unrolled = |n: u16| f.origin[n as usize] != f.look_up_of(n).map_or(u16::MAX, |j| f.look_ups[j].at);
    for (j, t) in f.live_look_ups().filter(|(_, t)| !inline && !unrolled(t.node)) {
        events[ne] = (f.nir.block[t.node as usize], f.keys.get(t.at as usize).copied().ok_or(defect)?, TEX, j as u16);
        ne += 1;
    }
    for k in 0..f.nir.len {
        let id = f.nir.order[k] as usize;
        match f.nir.nodes[id].kind {
            Kind::Tex if inline || unrolled(id as u16) => {
                events[ne] = (f.nir.block[id], key_of(id), NODE, k as u16);
                ne += 1;
            }
            /* a descriptor load stands where its `textureSize` does
             * ([`Fs::tex_size`]), a field's just before its `u2u32` */
            Kind::TexDesc { .. } => {
                events[ne] = (f.nir.block[id], key_of(id), NODE, k as u16);
                ne += 1;
            }
            /* a `demote_if` stands where its `if` did, after the compare it
             * tests (whose key is its first user's: this one's) */
            Kind::Alu(_) | Kind::Discard => {
                /* the compare a live `if` tests ends its block (above) */
                let b = f.nir.block[id];
                let what = if cond_of(b) == Some(id as u16) { COND } else { NODE };
                events[ne] = (b, key_of(id), what, k as u16);
                ne += 1;
            }
            Kind::Phi => {
                events[ne] = (f.nir.block[id], 0, PHI, k as u16);
                ne += 1;
            }
            /* a float array read (uniarray_highp): its offset where its IR
             * instruction stands, its load moved down to just before its
             * first reader (`nir_opt_move` of `load_ubo`, as the mediump
             * shader's, [`select`]: the offsets of the first two reads, then
             * both loads, then their sum). A read no operation reads (the
             * colour's store alone) has no reference */
            Kind::UniformIdx { .. } => {
                let first = f
                    .nir
                    .uses(id as u16)
                    .filter(|&(u, _)| matches!(f.nir.nodes[u as usize].kind, Kind::Alu(_)))
                    .map(|(u, _)| (f.nir.block[u as usize], key_of(u as usize)))
                    .min()
                    .ok_or(MaliError::UniformIndexed)?;
                if f.nir.uses(id as u16).any(|(u, _)| !matches!(f.nir.nodes[u as usize].kind, Kind::Alu(_))) {
                    return Err(MaliError::UniformIndexed);
                }
                events[ne] = (f.nir.block[id], key_of(id), OFFSET, k as u16);
                events[ne + 1] = (first.0, first.1, UBO, k as u16);
                ne += 2;
            }
            _ => {}
        }
    }
    let events = &mut events[..ne];
    events.sort_unstable_by_key(|e| *e);
    move_loads(f, events, scratch)?;
    let mut lv = Leaves {
        conv: [[None; 4]; MAX_VARYINGS],
        conv_hi: [0; MAX_VARYINGS],
        conv_swap: [0; MAX_VARYINGS],
        raw: [[None; 4]; MAX_VARYINGS],
        tex: [[None; 4]; MAX_LOOK_UPS],
        ubo: *ubo,
        ubo_words: [None; 2],
        ubo_off: [None; MAX_UBO_READS],
        ubo_half: [None; MAX_UBO_READS],
        ubo_lanes: [[None; 4]; MAX_UBO_READS],
        desc: [[None; 2]; MAX_SIZE_QUERIES],
        frag: None,
        frag_lanes: [None; 2],
    };
    let val = scratch.alloc_filled(MAX_NODES, None::<Src>).map_err(oom)?;
    let mut rows = 0u128;
    let none = [[None; 4]; MAX_VARYINGS];
    /* the 16-bit masks widened for 32-bit selects: (the compare's node,
     * the block of the widening, its value) */
    let mut wide = [(0u16, 0u8, 0u16); 8];
    let mut nwide = 0;
    /* a mediump colour of masks ([`mask_colour`]): each select the colour
     * alone reads is its 16-bit select at the store (`f2f16(bcsel)`
     * folded), and `nir_move_comparisons` puts its compare right before it
     * (intloop_int_compare.expect.json: each `ICMP_OR` then its `MUX.v2i16`,
     * in lane order): the 32-bit select is not emitted, its compare is at
     * the store ([`store_cmp`]) */
    let store_select = |id: usize| {
        !f.prec.highp
            && matches!(f.nir.nodes[id], NirNode { kind: Kind::Alu(Alu::B2f | Alu::Bcsel), bits: 32, .. })
            /* (a select of a varying's lane is a 32-bit `CSEL` narrowed at
             * the store, [`bool_colour`]; on either side, [`select32`]) */
            && !matches!(
                f.nir.nodes[id],
                NirNode { kind: Kind::Alu(Alu::Bcsel), src: [_, Val::Lane(..), _] | [_, _, Val::Lane(..)], .. }
            )
            && f.nir.uses(id as u16).all(|(u, _)| matches!(f.nir.nodes[u as usize].kind, Kind::Store { .. }))
    };
    /* an int's float the mediump colour alone reads: `f2fmp(i2f32(i))` is
     * `i2f16(i)` (nir_opt_algebraic.py), made at the store after the
     * compares and their `MUX` before it (deqp_i2fbool_fragment_58: the
     * `MUX.v2i16`, then `S32_TO_F32` and `FADD.f32 .h0`) */
    let store_i2f = |id: usize| {
        !f.prec.highp
            && !f.prec.colour_f32
            && f.prec.colour_int.is_none()
            && matches!(f.nir.nodes[id], NirNode { kind: Kind::Alu(Alu::I2f), bits: 32, width: 1, .. })
            && f.nir.uses(id as u16).count() > 0
            && f.nir.uses(id as u16).all(|(u, _)| matches!(f.nir.nodes[u as usize].kind, Kind::Store { .. }))
    };
    let at_store = |id: usize| {
        store_select(id)
            || store_i2f(id)
            || (matches!(f.nir.nodes[id], NirNode { kind: Kind::Alu(Alu::Icmp(_) | Alu::Fcmp(_)), bits: 32, .. })
                && f.nir.uses(id as u16).count() > 0
                && f.nir.uses(id as u16).all(|(u, _)| store_select(u as usize)))
    };
    /* in the scratch arena: at [`MAX_LOCALS`] the table is 24 KiB */
    let late = scratch.alloc_filled(MAX_LOCALS * 4, (0u16, Val::Undef)).map_err(|_| MaliError::OutOfScratch)?;
    let mut nlate = 0;
    let mut block = 0u8;
    for &(b, _, what, x) in events.iter() {
        while block < b {
            end_block(p, f, &lv, val, block)?;
            block += 1;
            p.cur = block;
        }
        match what {
            LOAD | TAIL_LOAD => convert(p, f, x as usize, &none, None, &mut lv, &mut rows)?,
            TEX => tex_highp(p, f, x as usize, &mut lv, val, &mut rows)?,
            /* a float array read's offset, held in its node's value until
             * its load ([`select::ubo_offset`], [`select::ubo_fetch`]) */
            OFFSET => {
                let id = f.nir.order[x as usize] as usize;
                let Kind::UniformIdx { dword, comps, .. } = f.nir.nodes[id].kind else { return Err(defect) };
                let idx = src32(f, &lv, val, f.nir.nodes[id].src[0])?;
                let off = if comps == 4 {
                    super::super::select::vec4_offset(p, ubo, dword, idx, &mut rows)?
                } else {
                    super::super::select::ubo_offset(p, ubo, dword, idx, &mut rows)?
                };
                val[id] = Some(Src::ssa(off));
            }
            /* a vec4 element's lanes from the lowest read to the highest
             * (unitype_100.expect.json: `IADD_IMM.i32 r0, r0^, #0x8` then
             * `LD_PKA.i64` of `fcols[fidx].ba`) */
            UBO if matches!(f.nir.nodes[f.nir.order[x as usize] as usize].kind, Kind::UniformIdx { comps: 4, .. }) => {
                let id = f.nir.order[x as usize] as usize;
                let off = val[id].and_then(|s| s.ssa_value()).ok_or(defect)?;
                let (lo, n) = super::super::select::lanes_read(&f.nir, id as u16)?;
                let w = super::super::select::vec4_fetch(p, off, lo, n, &mut rows)?;
                let k = f.ubo_idx[..f.nubo].iter().position(|&u| u as usize == id).ok_or(defect)?;
                for c in 0..n as usize {
                    lv.ubo_lanes[k][lo as usize + c] = Some(w[c]);
                }
            }
            UBO => {
                let id = f.nir.order[x as usize] as usize;
                let off = val[id].and_then(|s| s.ssa_value()).ok_or(defect)?;
                val[id] = Some(Src::ssa(super::super::select::ubo_fetch(p, off)?));
            }
            /* a loop header's phi reads the value of the body's end, made
             * later: filled once the body is selected (`late`) */
            PHI => {
                let id = f.nir.order[x as usize] as usize;
                let nd = f.nir.nodes[id];
                let header = f.nir.loops[..f.nir.nloops].iter().any(|r| r.header == b);
                /* a phi's source is the value's register whole: an fp16
                 * value's half is where its readers find it ([`src32`]), the
                 * copy out of SSA takes no swizzle */
                let s0 = src32(f, &lv, val, nd.src[0])?.swz(Swz::H01);
                let s1 = if header { Src::NULL } else { src32(f, &lv, val, nd.src[1])?.swz(Swz::H01) };
                let r = alu(p, Op::Phi, &[s0, s1])?;
                val[id] = Some(Src::ssa(r));
                if header {
                    if nlate == late.len() {
                        return Err(MaliError::TooManyValues);
                    }
                    late[nlate] = (r, nd.src[1]);
                    nlate += 1;
                }
            }
            _ => {
                let id = f.nir.order[x as usize] as usize;
                let nd = f.nir.nodes[id];
                /* `demote_if`: `DISCARD.b32` of the compare's mask
                 * (bifrost_compile.c:1979-1987), fused by opt.rs */
                if nd.kind == Kind::Discard {
                    /* `demote` and an integer compare's discard are drawn
                     * on the fp16 pairs' route alone ([`select`];
                     * deqp_ctrlflow_disc_basic_{always,uniform}) */
                    if !matches!(f.alu_of(nd.src[0]), Some((Alu::Fcmp(_), _))) && !kept_icmp(f, nd.src[0]) {
                        return Err(MaliError::DiscardForm);
                    }
                    let s = src32(f, &lv, val, nd.src[0])?;
                    p.push(Ins::new(Op::DiscardB32, &[], &[s]))?;
                    continue;
                }
                if nd.kind == Kind::Tex {
                    let j = f.look_up_of(id as u16).ok_or(defect)?;
                    tex_highp(p, f, j, &mut lv, val, &mut rows)?;
                    continue;
                }
                /* `pan_nir_load_va_desc`'s `load_ssbo` ([`tex_desc`]) */
                if let Kind::TexDesc { .. } = nd.kind {
                    tex_desc(p, f, &mut lv, val, id as u16)?;
                    continue;
                }
                if at_store(id) {
                    continue;
                }
                let Kind::Alu(op) = nd.kind else { return Err(defect) };
                /* a derivative's operand is widened and read whole by the
                 * pair graph's [`op`] alone (fsarith_138_deriv): on this
                 * route (a mediump shader's flattened regions, its masks,
                 * an array look-up, the fp32 island of gl_FragCoord) no
                 * reference draws one */
                if is_deriv(op) {
                    return Err(MaliError::FsOperandForm);
                }
                /* a refract chain's `pow` of a computed fp16 lane by a
                 * constant ([`chain_forms`]): widened, the fp32 expansion,
                 * narrowed to the low half (gm2_refrtex_4: `F16_TO_F32 r0,
                 * r0^.h0` .. `FEXP.f32`, `FADD.f32 r0.h0, r0^, 0x0.neg`) */
                if let (Alu::Fpow, 16, 1, Val::Const(k)) = (op, nd.bits, nd.width, nd.src[1]) {
                    let x = src32(f, &lv, val, nd.src[0])?.swz(Swz::H00);
                    let k = Src::of(Idx::Const(k));
                    val[id] = Some(Src::ssa(transc_rows(p, &mut rows, op, x, k, true)?).swz(Swz::H00));
                    continue;
                }
                /* any other fp16 `sin`, `cos`, `log2`, `exp2` or `pow`:
                 * Mesa widens it (`bi_lower_bit_size`), no reference draws
                 * one on this route (all_features.fragment.55's
                 * `sqrt(sin(vec4(b, b, 1, a)))` beside a flattened `if`,
                 * tests/mali_deqp_b/mali_deqp_fs55.rs); it had no row ([`emit::emit`]'s
                 * `Defect(IrIndex)`) */
                if is_transc(op) && nd.bits == 16 {
                    return Err(MaliError::Arithmetic);
                }
                /* the `vec2` of an fp16 look-up's two texels is its word
                 * ([`Fs::vec16`]): no instruction, the readers take it whole */
                if let (Alu::Vec2, 16, 2, [Val::Const(a), Val::Const(b), _]) = (op, nd.bits, nd.width, nd.src) {
                    val[id] = Some(Src::of(Idx::Const(a & 0xffff | (b & 0xffff) << 16)).swz(Swz::H01));
                    continue;
                }
                if op == Alu::Vec2 && nd.bits == 16 && nd.width == 2 {
                    let (x, y) = (src32(f, &lv, val, nd.src[0])?, src32(f, &lv, val, nd.src[1])?);
                    if f.texel(nd.src[0]).is_some()
                        && x.swz == Swz::H00
                        && y.swz == Swz::H11
                        && x.swz(Swz::H01) == y.swz(Swz::H01)
                    {
                        val[id] = Some(x.swz(Swz::H01));
                        continue;
                    }
                }
                let mut s = [Src::NULL; 3];
                /* the conversion of a varying's two lanes reads both
                 * ([`vectorise_int_sources`], `V2F32_TO_V2F16`) */
                let arity = if op == Alu::F2f16 && nd.width == 2 { 2 } else { op.arity() };
                for (k, y) in s.iter_mut().enumerate().take(arity) {
                    let v = nd.src[k];
                    *y = src32(f, &lv, val, v)?;
                    /* an fp16 operation's sources ([`Fs::alu16`]): a vector
                     * of two read whole, a constant's half in both lanes as
                     * a lane's is (`bi_alu_src_index`) */
                    if nd.bits == 16 {
                        /* a `vec2`'s sources are halves ([`Fs::pair16`]) */
                        let whole = op != Alu::Vec2
                            && matches!(v, Val::Lane(m, _) if nd.width == 2 && f.nir.nodes[m as usize].width == 2);
                        if whole {
                            *y = y.swz(Swz::H01);
                        } else if matches!(v, Val::Const(_)) {
                            /* a pair [`vectorize16`] made holds a word of two
                             * halves; a `vec2`'s constant is one half
                             * ([`Fs::alu16`]'s `vec2(1.75, f)`, `MKVEC.v2i16
                             * r1, u4.w0.h0, r1^.h0` of the word 0x3f003f00:
                             * deqp_fs16const_scalar_conversion_fragment_40) */
                            let word = pairs16 && nd.width == 2 && op != Alu::Vec2;
                            *y = y.swz(if word { Swz::H01 } else { Swz::H00 });
                        } else if op == Alu::Vec2
                            && matches!(v, Val::Lane(m, _) if matches!(
                                f.nir.nodes[m as usize],
                                NirNode { kind: Kind::Alu(Alu::Icmp(_)), bits: 32, width: 1, .. }
                            ))
                        {
                            /* the `vec2` of two 32-bit masks ([`vectorize16`]'s
                             * `phi_store` pair): each one's low half
                             * (`MKVEC.v2i16 r3, r3^.h0, r4^.h0`) */
                            *y = y.swz(Swz::H00);
                        } else if matches!(op, Alu::Icmp(_))
                            && matches!(v, Val::Lane(m, _) if f.nir.nodes[m as usize].bits == 32 && nd.width == 1)
                        {
                            /* a 32-bit boolean (a bool uniform's word) a
                             * 16-bit compare takes: resized to the mask's
                             * width (`make_sources_canonical`'s `i2i16`), its
                             * low half (deqp_intval_reslib_bvec_fs's
                             * `ICMP_OR.v2u16.eq.m1 r1, r1^.h00, u3.w0.h00, 0x0`).
                             * A conversion of a 32-bit float (the cube level's
                             * `F32_TO_S32.rtz`, cubelodf) reads it whole */
                            *y = y.swz(Swz::H00);
                        }
                    }
                }
                /* `b2i32` of a 16-bit mask keeps its source's width (no arm
                 * of `lower_alu_instr` resizes a `b2i32`): the 32-bit `MUX`
                 * reads the half replicated into a word (`bi_lower_swizzle`'s
                 * `MKVEC.v2i16 m.h0, m.h0`, which opt.rs makes `IADD.v2u16
                 * r0, r0^.h00, 0x0`; deqp_intval_reslib_mixed_fs). The half
                 * is the lane's own: lane y of a pair of masks is its high
                 * half (deqp_audit_d1_conv_bvec2_int_to_ivec3_fs: `IADD.v2u16
                 * r2, r0.h11, 0x0`) */
                if op == Alu::B2i && nd.bits == 32 {
                    if let Val::Lane(c, _) = nd.src[0] {
                        if f.nir.nodes[c as usize].bits == 16 {
                            let h = if s[0].swz == Swz::H11 { s[0] } else { s[0].swz(Swz::H00) };
                            s[0] = Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &[h, h])?);
                        }
                    }
                }
                /* the other way, a 16-bit `bcsel_pan` of a 32-bit compare's
                 * mask reads its low half (`i2i16`, a swizzle; case 218's
                 * `MUX.v2i16 r0, r1^.h00, r0^.h00, r2^.h00`) */
                if op == Alu::Bcsel && nd.bits == 16 {
                    if let Val::Lane(c, _) = nd.src[0] {
                        if f.nir.nodes[c as usize].bits == 32 {
                            s[0] = s[0].swz(Swz::H00);
                        }
                    }
                }
                /* `pan_nir_lower_bool_to_bitsize`: a 32-bit `bcsel_pan` of a
                 * 16-bit compare's mask reads it through `i2i32`, made before
                 * the select and CSE'd (fbload_predif_fs_coord.stderr: one
                 * `%12 = i2i32 %11` for both selects, `S16_TO_S32 r3, r0.h0`) */
                if op == Alu::Bcsel && nd.bits == 32 {
                    if let Val::Lane(c, _) = nd.src[0] {
                        if f.nir.nodes[c as usize].bits == 16 {
                            let b = f.nir.block[id];
                            let seen = wide[..nwide].iter().find(|w| w.0 == c && f.nir.dominates(w.1, b));
                            s[0] = Src::ssa(match seen {
                                Some(w) => w.2,
                                None => {
                                    if nwide == wide.len() {
                                        return Err(MaliError::TooManyValues);
                                    }
                                    let r = row(p, &mut rows, Row { op: Alu::I2i32, bits: 32, width: 1 }, &s[..1])?;
                                    wide[nwide] = (c, b, r);
                                    nwide += 1;
                                    r
                                }
                            });
                        }
                    }
                }
                val[id] = Some(Src::ssa(row(p, &mut rows, Row { op, bits: nd.bits, width: nd.width }, &s)?));
            }
        }
    }
    /* the blocks after the last event: their branches, then the colour's
     * conversions and the stores in the last live one */
    let last = (0..f.nir.nblocks).rev().find(|&b| !p.blocks[b as usize].dead).unwrap_or(0);
    while block < last {
        end_block(p, f, &lv, val, block)?;
        block += 1;
        p.cur = block;
    }
    for &(r, v) in &late[..nlate] {
        /* the register whole, as the pre-header's source (`PHI` above): a
         * 16-bit pair's phi whose latch value is another pair's phi
         * (deqp_loops2_fs_for_uni_compound_statement's `res.zwxy`) */
        let s = src32(f, &lv, val, v)?.swz(Swz::H01);
        let k = p.as_slice().iter().position(|i| i.op == Op::Phi && i.dest[0].idx == Idx::Ssa(r, 0)).ok_or(defect)?;
        p.ins[k].src[1] = s;
    }
    /* a highp ES 3.00 output is stored at fp32 (`bi_emit_fragment_out` of
     * an `nir_type_float32` store): its four words as computed, ATEST on
     * the alpha's, `BLEND.v4.f32` of the collected vector (case114_f.
     * expect.json: `ATEST ... r3`, `BLEND.slot2.v4.f32.end @r0:r1:r2:r3`;
     * alu_divloop's constant alpha `0x3F800000`). A deferred load stands
     * before them: its first use is the store (`nir_opt_move`). A highp
     * integer output's words are stored as they are, `BLEND.v4.s32`/`.u32`,
     * its ATEST on the constant alpha 1.0 (fbload_fbload_int.expect.json,
     * es3prec_int_highp_mul.expect.json) */
    let int = f.prec.colour_int;
    let integer = int.is_some();
    if f.prec.colour_f32 || integer {
        /* `nir_opt_move` puts a deferred load before its first reader: the
         * alpha's is ATEST (`atest_pan`), the others' the colour's `vec4`,
         * which NIR has after it (intbig_case79.stderr; unitype_100.expect
         * .json's flat `LD_VAR_BUF_IMM` of `v_col.rg` after `ATEST`) */
        let mut load = |p: &mut Prog<'_>, lv: &mut Leaves, rows: &mut u128, v: Val| -> Result<(), MaliError> {
            if let Some((false, k, _)) = load_lane(f, v)? {
                if deferred[k as usize] {
                    deferred[k as usize] = false;
                    convert(p, f, k as usize, &none, None, lv, rows)?;
                }
            }
            Ok(())
        };
        /* a mediump or lowp integer output: `nir_lower_mediump_io` narrows
         * the store (`i2imp`), so the colour is four 16-bit lanes in two
         * registers, `BLEND.v4.s16`/`.u16` (`bi_emit_fragment_out`'s
         * `sr_count` 2). The narrowing reads the load, which therefore
         * stands before ATEST; each register is its pair of lanes, a lane
         * and the padding 0 `MKVEC.v2i16 a.h0, #0`, which
         * `bi_lower_mkvec_swz` makes `U16_TO_U32 a.h0`, and two constants
         * one word (es3prec_uint_mediump_mul.expect.json:
         * `LD_VAR_BUF_IMM` .. `ATEST` .. `U16_TO_U32 r0, r0^.h0`, `MOV.i32
         * r1, 0x0`, `BLEND.v4.u16 @r0:r1`). A pair of two lanes, or further
         * targets, has no reference ([`FsPrecision::of`] keeps such outputs
         * out) */
        if let Some(fmt) = int.filter(|g| g.is_16()) {
            if targets(f).next().is_some() {
                return Err(MaliError::IntColour);
            }
            for v in c {
                load(p, &mut lv, &mut rows, v)?;
            }
            let atest = [
                Src::of(Idx::Reg(60)),
                Src::of(Idx::Const(F32_ONE)),
                Src::of(Idx::Special(Special::AtestDatum, false)),
            ];
            let t = alu(p, Op::Atest, &atest)?;
            let mut w = [Src::NULL; 2];
            for (k, x) in w.iter_mut().enumerate() {
                *x = match (c[2 * k], c[2 * k + 1]) {
                    (Val::Const(a), Val::Const(b)) => Src::of(Idx::Const(a & 0xffff | (b & 0xffff) << 16)),
                    (v, Val::Const(0)) => {
                        let lo = src32(f, &lv, val, v)?.swz(Swz::H00);
                        Src::ssa(alu(p, Op::U16ToU32, &[lo])?)
                    }
                    _ => return Err(MaliError::IntColour),
                };
            }
            let col = alu(p, Op::Collect, &w)?;
            blend(p, 0, col, t, 2, fmt)?;
            f.rows = rows;
            return preloads(p);
        }
        if !integer {
            load(p, &mut lv, &mut rows, c[3])?;
        }
        let mut s = [Src::NULL; 4];
        for (x, v) in s.iter_mut().zip(c) {
            *x = match src32(f, &lv, val, v) {
                Ok(x) => x,
                Err(_) if load_lane(f, v)?.is_some() => Src::NULL,
                Err(e) => return Err(e),
            };
        }
        /* the look-up's own vector stored whole: `bi_emit_tex_valhall`
         * collects its def right after the split (the `vec4` the store
         * reads), before ATEST; any other colour is collected at the store
         * (fbload_mipgen.stderr's `COLLECT.i32 %32^, %33^, %34^, %35` then
         * `ATEST`, against fbload_isamp's `ATEST` then `COLLECT`). Its place
         * moves the pressure the scheduler weighs (sched.rs) */
        let whole = f.look_ups().iter().any(|t| (0..4).all(|i| c[i] == Val::Lane(t.node, i as u8)));
        let early = if whole { Some(alu(p, Op::Collect, &s)?) } else { None };
        let alpha = if integer { Src::of(Idx::Const(F32_ONE)) } else { s[3] };
        let t = alu(p, Op::Atest, &[Src::of(Idx::Reg(60)), alpha, Src::of(Idx::Special(Special::AtestDatum, false))])?;
        for (x, v) in s.iter_mut().zip(c) {
            if x.idx == Idx::Null {
                load(p, &mut lv, &mut rows, v)?;
                *x = src32(f, &lv, val, v)?;
            }
        }
        let col = match early {
            Some(col) => col,
            None => alu(p, Op::Collect, &s)?,
        };
        blend(p, 0, col, t, 4, int.unwrap_or(RegFmt::F32))?;
        /* each further target: its words collected and its own BLEND on
         * the one coverage (fsout_55_es3mrt.expect.json) */
        for (rt, lanes) in targets(f) {
            let mut s = [Src::NULL; 4];
            for (x, v) in s.iter_mut().zip(lanes) {
                *x = src32(f, &lv, val, v)?;
            }
            let col = alu(p, Op::Collect, &s)?;
            blend(p, rt, col, t, 4, int.unwrap_or(RegFmt::F32))?;
        }
        f.rows = rows;
        return preloads(p);
    }
    /* a mediump colour of masks with further targets: no reference */
    if targets(f).next().is_some() {
        return Err(MaliError::FragOutput);
    }
    let words = [word_of(f, c[0], c[1])?, word_of(f, c[2], c[3])?];
    /* a lane converted alone and in a pair is not referenced */
    for w in words {
        if let Word::Lanes(a, b) = w {
            for x in [a, b] {
                let Some((u, k, l)) = load_lane(f, x)? else { continue };
                for o in words {
                    let Word::Pair(pa, _) = o else { continue };
                    if load_lane(f, pa)?.is_some_and(|(u1, k1, l1)| u1 == u && k1 == k && l1 / 2 == l / 2) {
                        return Err(MaliError::ColourForm);
                    }
                }
            }
        }
    }
    /* the conversions at the store, in lane order; a lane converted once */
    let mut conv = [(Val::Undef, Src::NULL); 4];
    let mut nconv = 0;
    let mut pair = [0u16; 2];
    /* a deferred load, before the first conversion that reads it */
    let mut load = |p: &mut Prog<'_>, lv: &mut Leaves, rows: &mut u128, x: Val| -> Result<(), MaliError> {
        if let Some((false, k, _)) = load_lane(f, x)? {
            if deferred[k as usize] {
                deferred[k as usize] = false;
                convert(p, f, k as usize, &none, None, lv, rows)?;
            }
        }
        Ok(())
    };
    for (k, w) in words.iter().enumerate() {
        match *w {
            Word::Pair(a, b) => {
                load(p, &mut lv, &mut rows, a)?;
                let s = [src32(f, &lv, val, a)?, src32(f, &lv, val, b)?];
                pair[k] = row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 2 }, &s)?;
            }
            Word::Lanes(a, b) => {
                for x in [a, b] {
                    if matches!(x, Val::Const(_)) || conv[..nconv].iter().any(|e| e.0 == x) {
                        continue;
                    }
                    load(p, &mut lv, &mut rows, x)?;
                    /* `f2fmp(b2f32(c))` is `b2f16(c)` (nir_opt_algebraic.py:1980):
                     * the conversion of a boolean lane is its 16-bit MUX, read
                     * as the mask's low half. An fp16 lane ([`Fs::alu16`]) is
                     * stored as it is. `f2f16` of a select of two constants
                     * is folded into a select of the two converted constants
                     * (`nir_try_constant_fold_alu`, nir_opt_constant_folding.c:
                     * 58-150, `_mesa_float_to_half` rounding to nearest
                     * even): a 16-bit select (fbload_predif_fs_coord.
                     * expect.json: `MUX.v2i16 r0, u3.w1, 0x34000000.h11,
                     * r0^.h00`). It reads the mask's low half: a 16-bit
                     * mask's own, a 32-bit one's through `i2i16`
                     * (`pan_nir_lower_bool_to_bitsize`), a `MOV.i32` the copy
                     * propagation takes (bifrost_compile.c:3228-3234; the
                     * `b2f16` of a 32-bit compare, s4_flt.expect.json's
                     * `FCMP_OR.f32` then `MUX.v2i16 .., r0^.h00`). A select
                     * with a side that is no constant is not folded, and
                     * narrowed after it (s4_b2f.expect.json: `CSEL.u32.eq`
                     * then `FADD.f32 r0.h0`) */
                    if let Some((Alu::B2f | Alu::Bcsel, [Val::Lane(c, _), ..])) = f.alu_of(x) {
                        store_cmp(p, f, &lv, val, &mut rows, c as usize)?;
                    }
                    /* the int's float left to the store ([`store_i2f`]) */
                    if let Val::Lane(n, _) = x {
                        if store_i2f(n as usize) && val[n as usize].is_none() {
                            let s = [src32(f, &lv, val, f.nir.nodes[n as usize].src[0])?];
                            let r = row(p, &mut rows, Row { op: Alu::I2f, bits: 32, width: 1 }, &s)?;
                            val[n as usize] = Some(Src::ssa(r));
                        }
                    }
                    let h00 = |r: u16| Src::ssa(r).swz(Swz::H00);
                    let r = match f.alu_of(x) {
                        _ if f.is_f16(x) || f.texel(x).is_some_and(|(j, _)| f.tex_f16(j)) => src32(f, &lv, val, x)?,
                        Some((Alu::B2f, [c, ..])) => {
                            let s = [src32(f, &lv, val, c)?];
                            h00(row(p, &mut rows, Row { op: Alu::B2f, bits: 16, width: 1 }, &s)?)
                        }
                        /* the select of a varying's lane by a product's
                         * mixed masks ([`Fs::mix_product`]): the lane
                         * narrowed alone, then the 16-bit select */
                        Some((Alu::Bcsel, [c, l, Val::Const(0)])) if f.mix_select(x) => {
                            let lane = [src32(f, &lv, val, l)?];
                            let lane = h00(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &lane)?);
                            let zero = Src::of(Idx::Const(0)).swz(Swz::H00);
                            let s = [src32(f, &lv, val, c)?.swz(Swz::H00), lane, zero];
                            h00(row(p, &mut rows, Row { op: Alu::Bcsel, bits: 16, width: 1 }, &s)?)
                        }
                        Some((Alu::Bcsel, [c, Val::Const(t), Val::Const(e)])) => {
                            let k = |b: u32| -> Result<Src, MaliError> {
                                Ok(Src::of(Idx::Const(u32::from(f16_rtne(b).ok_or(MaliError::Fp16Inexact)?)))
                                    .swz(Swz::H00))
                            };
                            let s = [src32(f, &lv, val, c)?.swz(Swz::H00), k(t)?, k(e)?];
                            h00(row(p, &mut rows, Row { op: Alu::Bcsel, bits: 16, width: 1 }, &s)?)
                        }
                        _ => {
                            let s = [src32(f, &lv, val, x)?];
                            h00(row(p, &mut rows, Row { op: Alu::F2f16, bits: 16, width: 1 }, &s)?)
                        }
                    };
                    conv[nconv] = (x, r);
                    nconv += 1;
                }
            }
            Word::Const(_) | Word::Tex(..) | Word::TexSwapped(..) => {}
        }
    }
    let half = |x: Val| -> Result<Src, MaliError> {
        Ok(match x {
            Val::Const(b) => Src::of(Idx::Const(f16_exact(b).ok_or(MaliError::Fp16Inexact)? as u32)).swz(Swz::H00),
            _ => conv[..nconv].iter().find(|e| e.0 == x).ok_or(defect)?.1,
        })
    };
    let tex_word = |j: u8, h: u8| lv.tex.get(j as usize).and_then(|w| w[h as usize & 3]).ok_or(defect);
    /* ATEST on the alpha: the constant's half, or its converted half */
    let at = match words[1] {
        _ if matches!(c[3], Val::Const(_)) => half(c[3])?,
        Word::Lanes(_, b) => half(b)?,
        Word::Pair(..) => Src::ssa(pair[1]).swz(Swz::H11),
        Word::Tex(j, h) => Src::ssa(tex_word(j, h)?).swz(Swz::H11),
        /* the swapped word's high lane is the look-up word's low half
         * (gm2_texswz_4's `ATEST .. r0.h0`) */
        Word::TexSwapped(j, h) => Src::ssa(tex_word(j, h)?).swz(Swz::H00),
        Word::Const(_) => return Err(defect),
    };
    let t = alu(p, Op::Atest, &[Src::of(Idx::Reg(60)), at, Src::of(Idx::Special(Special::AtestDatum, false))])?;
    let mut out = [Src::NULL; 2];
    for (k, o) in out.iter_mut().enumerate() {
        *o = match words[k] {
            Word::Const(w) => Src::of(Idx::Const(w)),
            Word::Pair(..) => Src::ssa(alu(p, Op::MovI32, &[Src::ssa(pair[k])])?),
            Word::Tex(j, h) => Src::ssa(alu(p, Op::MovI32, &[Src::ssa(tex_word(j, h)?)])?),
            /* `MKVEC.v2i16 w.h1, w.h0`: opt.rs makes it `IADD.v2u16 r1,
             * r1^.h10, 0x0` (gm2_texswz_4) */
            Word::TexSwapped(j, h) => {
                let w = Src::ssa(tex_word(j, h)?);
                let s = [w.swz(Swz::H11), w.swz(Swz::H00)];
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?)
            }
            Word::Lanes(a, b) => {
                let s = [half(a)?, half(b)?];
                Src::ssa(row(p, &mut rows, Row { op: Alu::Vec2, bits: 16, width: 2 }, &s)?)
            }
        };
    }
    let col = alu(p, Op::Collect, &out)?;
    blend(p, 0, col, t, 2, RegFmt::F16)?;
    f.rows = rows;
    for &n in &f.cap_nodes[..usize::from(f.ncap)] {
        if let Some(v) = val.get(usize::from(n)).copied().flatten().and_then(|s| s.ssa_value()) {
            p.cap.set(v);
            p.cap_words.set(v);
        }
    }
    preloads(p)
}

/// The mediump shader `f`'s colour is joined at 32 bits by a flattened
/// `if` on an fp16 compare (walk_if.rs `sel32`): a lane is a 32-bit
/// `bcsel` of the compare's 16-bit mask over a varying's lane as loaded, an
/// integer's float, an fp32 constant or a widened fp16 lane. Mesa's
/// program is a highp shader's over these ([`select_highp`]): the mask
/// widened once (`S16_TO_S32`), a `CSEL.u32.eq` per lane, each narrowed at
/// the colour store (`FADD.f32 r.h0, r, 0x0.neg`, then `MKVEC.v2i16`;
/// deqp_ctrlflow_fs_vec_cond's selects). No look-up, kept branch, loop or
/// discard.
pub fn select32(f: &Fs<'_>) -> bool {
    if f.prec.highp || f.nlook != 0 || f.discards != 0 || f.nir.nifs != 0 || f.nir.nloops != 0 {
        return false;
    }
    let Some(c) = f.colour else { return false };
    let sel32 = |v: Val| {
        matches!(v, Val::Lane(n, _) if matches!(
            f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::Bcsel), bits: 32, width: 1, src: [m, ..] } if f.mask16(m) || f.mask32(m) || lanes_mask32(f, m)
        ))
    };
    c.iter().any(|&v| sel32(v))
}

/// A discard's condition that is an integer compare's 32-bit mask in a
/// mediump shader's kept loop (`if (i > 0) discard;`, [`Fs::discard`]):
/// `DISCARD.b32` of the mask, which opt.rs lowers unfused to
/// `DISCARD.f32.ne mask, 0x0` (deqp_discard_dynloop_always).
fn kept_icmp(f: &Fs<'_>, c: Val) -> bool {
    f.nir.nloops > 0
        && !f.prec.highp
        && matches!(c, Val::Lane(n, _) if matches!(
            f.nir.nodes[n as usize],
            NirNode { kind: Kind::Alu(Alu::Icmp(_) | Alu::Iand), bits: 32, width: 1, .. }
        ))
}

/// The outputs past location 0 the shader stores ([`Fs::targets`]), as
/// (render target, lanes), in target order: the order of their `BLEND`s,
/// as `pan_nir_lower_fs_outputs` emits one per written slot.
pub(super) fn targets(f: &Fs<'_>) -> impl Iterator<Item = (u8, [Val; 4])> {
    f.targets.into_iter().enumerate().filter_map(|(k, t)| t.map(|l| (k as u8 + 1, l)))
}

/// The `BLEND` of render target `rt`: the colour vector `col` (in r0..,
/// [`super::super::ra`] precolours it), the coverage `cov` ATEST wrote, the
/// target's descriptor (`blend_descriptor_<rt>`, the only field naming the
/// target, docs/notes/mali-fragment-outputs.md "The BLEND word").
pub(in super::super) fn blend(
    p: &mut Prog<'_>,
    rt: u8,
    col: u16,
    cov: u16,
    sr_count: u8,
    fmt: RegFmt,
) -> Result<u16, MaliError> {
    alu(
        p,
        Op::Blend { sr_count, fmt },
        &[
            Src::ssa(col),
            Src::ssa(cov),
            Src::of(Idx::Special(Special::BlendDescriptor(rt), false)),
            Src::of(Idx::Special(Special::BlendDescriptor(rt), true)),
            Src::NULL,
        ],
    )
}
