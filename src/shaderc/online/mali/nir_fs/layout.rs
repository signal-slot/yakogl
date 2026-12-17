// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The varyings' layout ([`layout`]) and the lanes the link keeps
//! ([`kept_whole`]).

use super::*;

/// Mesa's link keeps every lane of varying `loc` (its input node `node`),
/// not only the lanes the program reads (`roots`): true when GLSL's
/// `lower_precision` converts it in a tree it lowers. The pass converts
/// the whole variable at each dereference (`f2fmp` of the deref, before
/// the swizzle: lower_precision.cpp:724-733), and the link
/// (`nir_opt_varyings_bulk`, gl_nir_linker.c:1524) runs while that vector
/// conversion still reads every lane of the loads; the lanes no one reads
/// are dropped only when the fragment shader is compiled after it
/// (`nir_lower_alu_width`, then `nir_opt_dce`). Measured with Mesa
/// 26.2.1's driver on the drm-shim: a mediump float varying of a mediump
/// shader that an fp16 operation reads (fsvec_*, the discards of
/// discard_81_branchquad, the integers of intloop_*), or that a lowered
/// colour takes as it is (cmp_*, fsload_*), is stored and loaded whole.
/// A highp shader, a highp varying and an integer one (`caps->int16` is
/// false, pan_screen.c:591) are not converted, and neither is a colour
/// that holds an fp32 value (case 89's `float(v_idx) / 4.0`,
/// intbool_89_flatlast; a highp varying's lane, hp_var2; a highp
/// uniform's, hp_uni; a highp sampler's texel, hp_tex): those keep the
/// lanes read. A highp ES 3.00 output is a lowered tree converted back
/// (es3_hpout loads `.v4`). A colour lane of a form not measured either
/// way is refused ([`MaliError::FsVaryingLoad`]).
pub(super) fn kept_whole(
    f: &Fs<'_>,
    m: &Module<'_>,
    loc: u8,
    node: u16,
    roots: &[Val],
    all_read: bool,
) -> Result<bool, MaliError> {
    let mediump = |l: u8| {
        !f.prec.highp
            && (l as usize) < MAX_VARYINGS
            && f.prec.other >> (l & 31) & 1 == 0
            && m.inputs.iter().any(|d| d.kind == IoKind::Varying && d.location == l && is_float_varying(d.gl_type))
    };
    let reads = |src: &[Val]| src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n == node));
    let reached =
        |id: u16, width: u8| (0..width.max(1)).any(|k| roots.iter().any(|&r| reaches(f, r, Val::Lane(id, k))));
    let order = &f.nir.order[..f.nir.len];
    /* a vector float `!=` of the lanes (the walk's `Fne` arm, fp32 at
     * either precision) keeps the varying whole in a mediump shader, its
     * operands highp or not, as a vector conversion through a swizzle does
     * (below). Measured: deqp_arith_op_float_notequal_fs_highp's
     * `notEqual(in0, in1)` of `highp vec2 in0 = v_in0.wy` loads both
     * varyings `.v4`, where the scalar `v_in0.z != v_in1.x` of
     * op_binary_not_equal_fs_highp reads the lanes */
    let vector_fne = !f.prec.highp
        && (loc as usize) < MAX_VARYINGS
        && order.iter().any(|&id| {
            let nd = f.nir.nodes[id as usize];
            nd.kind == Kind::Alu(Alu::Fcmp(Cmpf::Ne))
                && nd.bits == 32
                && reads(&nd.src[..2])
                && reached(id, 1)
                && f.is_vector_node(id)
        });
    /* so does a swizzle of two or more lanes of a highp varying in a
     * mediump shader ([`Fs::hp_lane`]). Measured: deqp_fclane_op_pair_yz's
     * `highp vec2 in0 = v_in0.wy`, op_pair_xyz's `v_in0.zxy` and
     * deqp_mixcol_ck_scale_highp's `.wy` load `.v4` and the vertex shader
     * stores every lane, where a scalar's `highp float in0 = v_in0.z`
     * loads the lane read (deqp_arith_op_binary_div_fs_highp, and
     * deqp_mixprec3_hp_vec3_sum's `v_in0.z` beside `v_in1.yzx`). Which
     * pass keeps the vector whole at the link is not read from Mesa, the
     * bytes are (as the vector integer conversion's below) */
    /* the lanes one live IR instruction reads of the varying itself (a
     * swizzle of its dereference: a local's store, an operation) */
    let swizzle = |i: usize, op: &ir::Op| -> u8 {
        let mask = match *op {
            ir::Op::StoreLocal { write_mask, .. } => write_mask,
            ir::Op::Alu(..) => (1u8 << width_of(m, ir::ValueId(i as u32)).min(4)) - 1,
            _ => 0,
        };
        let mut lanes = 0u8;
        op.for_each_src(|s| {
            if matches!(m.def(s.val), Some(ir::Op::LoadInput { slot: IoSlot::Varying(l), .. }) if *l == loc) {
                for k in (0..4).filter(|&k| mask >> k & 1 != 0) {
                    lanes |= 1 << (s.swizzle[k] & 3);
                }
            }
        });
        lanes
    };
    let vector_hp = !f.prec.highp
        && (loc as usize) < MAX_VARYINGS
        && f.prec.other >> (f.mat_base(loc) & 31) & 1 != 0
        && m.instrs
            .iter()
            .enumerate()
            .any(|(i, op)| f.ir_live.get(i).copied().unwrap_or(false) && swizzle(i, op).count_ones() > 1)
        && !hp_compares_only(f, m, node);
    if vector_fne || vector_hp {
        return Ok(true);
    }
    /* a highp shader (fsload_highp), a highp varying (fsload_hp_var2), an
     * integer one (intbool_89_flatlast's v_idx): no `f2fmp`, the lanes
     * read */
    if !mediump(loc) {
        return Ok(false);
    }
    /* an fp16 operation reads a lane: arithmetic, a phi or a compare of
     * the lowered tree (fsvec_fract_mediump.expect.json loads `.v4` where
     * `fract(v.x)` reads one lane; discard_81_branchquad's compares read
     * y and w) */
    let fp16_op = order.iter().any(|&id| {
        let nd = f.nir.nodes[id as usize];
        let arity = match nd.kind {
            Kind::Alu(op) => op.arity(),
            Kind::Phi => 2,
            _ => 0,
        };
        nd.bits == 16 && reads(&nd.src[..arity]) && reached(id, nd.width)
    });
    /* an integer made of fp16 lanes (intloop_int_compare.expect.json and
     * intloop_tri_int.expect.json load `.v4` where the colour reads two
     * and three lanes) */
    let int_of = order.iter().any(|&id| {
        let nd = f.nir.nodes[id as usize];
        let from_lane = |v: Val| match f.alu_of(v) {
            Some((op, s)) if !op.is_int() => reads(&s[..op.arity()]),
            _ => false,
        };
        nd.kind == Kind::Alu(Alu::F2i32) && from_lane(nd.src[0]) && reached(id, 1)
    });
    /* an integer's conversion of the lanes as loaded (`f2i32(f2fmp(a))` is
     * `f2i32(a)`, nir_opt_algebraic.py:2002). Measured: a scalar `int(v.z)`
     * leaves the lanes read (deqp_intval_opfs_add_int_mediump's `int(v_in0.z)`
     * and `int(v_in1.x)`: one `.v2` load of the two), a vector conversion
     * through a swizzle keeps the varying whole (deqp_intval_opfs_cmp_ivec3's
     * `ivec3(v_in0.zxy)` and deqp_intval_opfs_sub_assign_ivec2_lowp's
     * `ivec2(v_in0.wy)`: `.v4` loads, every lane stored). The vector's
     * `f2fmp` is still read whole at the link; which pass keeps it there
     * is not read from Mesa, the bytes are */
    let vector_int = order.iter().any(|&id| {
        let nd = f.nir.nodes[id as usize];
        nd.kind == Kind::Alu(Alu::F2i) && reads(&nd.src[..1]) && reached(id, 1) && f.is_vector_node(id)
    });
    /* a float `!=` of the lanes, which Mesa compares at fp32 (the walk's
     * `Fne` arm): the `f2fmp` of each operand is still read at the link.
     * Measured: deqp_arith_op_binary_not_equal_fs_mediump's `v_in0.z !=
     * v_in1.x` and op_float_notequal_fs_mediump's `notEqual(v_in0.wy,
     * v_in1.yx)` load both varyings `.v4`; so does another fp32 compare
     * of two lanes (the late rule's, [`Fs::varying_cmp16`]:
     * deqp_fsint_step_float_lowp's lowp `step(v_in0.z, v_in1.x)` loads
     * both `.v4`) */
    let fne = order.iter().any(|&id| {
        let nd = f.nir.nodes[id as usize];
        matches!(nd.kind, Kind::Alu(Alu::Fcmp(_))) && nd.bits == 32 && reads(&nd.src[..2]) && reached(id, 1)
    });
    /* an fp32 product or sum reads a lane as loaded (the walk's arm for an
     * integer's float beside a varying's lane): the vector's `f2fmp` is
     * still read whole at the link. Measured: deqp_mixcol_int_uniform's
     * `vec4(e, d, c, b) * a` loads `.v4` where the products read x and z */
    /* (or a 32-bit select of a lane, [`Fs::op`]'s `fmul` of a 32-bit
     * boolean's float and a varying's lane: no reference draws it) */
    /* Not a lane of an integer's highp tree ([`int_high`]), which reads
     * the lanes alone: deqp_dg_global_cond2's `e = k.t` read by the fp32
     * product loads `k.y` (`LD_VAR_BUF_IMM.f32 @r4, index:0x10`) and the
     * vertex shader stores no `k.x` */
    let fp32_op = order.iter().any(|&id| {
        let nd = f.nir.nodes[id as usize];
        matches!(nd.kind, Kind::Alu(Alu::Fmul | Alu::Fadd | Alu::Ffma | Alu::Bcsel))
            && !f.int_island(Val::Lane(id, 0), 0)
            && nd.bits == 32
            && reads(&nd.src)
            && reached(id, 1)
    });
    if fp16_op || int_of || vector_int || fne || fp32_op {
        return Ok(true);
    }
    /* the colour takes a lane as it is: converted with the colour's tree
     * when lower_precision lowers that tree, which it does when every lane
     * is mediump */
    let colour = f.colour.ok_or(MaliError::NoColour)?;
    if !reads(&colour) {
        /* no fp16 operation and no colour lane reads it: a cube look-up's
         * direction, read raw at fp32 (varyconst_101_cubebias: the lanes
         * read, `.v2`), or a scalar integer conversion of the lane as
         * loaded (above), or an integer's highp tree ([`int_high`], read
         * at fp32, the lanes read); any other reader has no reference */
        let other = order.iter().any(|&id| {
            let nd = f.nir.nodes[id as usize];
            let (arity, src) = f.srcs_of(Val::Lane(id, 0)).unwrap_or((0, nd.src));
            nd.kind != Kind::Tex
                && nd.kind != Kind::Alu(Alu::F2i)
                && !f.int_island(Val::Lane(id, 0), 0)
                && reads(&src[..arity])
                && reached(id, nd.width)
        });
        return if other { Err({ std::eprintln!("CFTRACE FsVaryingLoad {}:{}", file!(), line!()); MaliError::FsVaryingLoad }) } else { Ok(false) };
    }
    let (mut fp32, mut unknown) = (false, false);
    for v in colour {
        let n = match v {
            Val::Const(_) => continue,
            Val::Lane(n, _) => n,
            _ => {
                unknown = true;
                continue;
            }
        };
        let nd = f.nir.nodes[n as usize];
        match nd.kind {
            /* gl_PointCoord, mediump in ES 1.00 (pointcoordvary.expect.json:
             * `v_color.b` beside it loads `.v4`) */
            Kind::Input { .. } if Some(n) == f.pcoord => {}
            Kind::Input { .. } if Some(n) == f.fz => unknown = true,
            Kind::Input { .. } => match f.inputs.iter().position(|&x| x == Some(n)) {
                Some(l) if mediump(l as u8) => {}
                /* hp_var2: `vec4(a.x, b.y, ..)`, b highp, keeps a.x alone */
                Some(_) => fp32 = true,
                None => unknown = true,
            },
            /* an integer's highp tree narrowed at the store ([`int_high`]):
             * fp32 as case 89's (deqp_dg_global_cond2 keeps `k.y` alone) */
            Kind::Alu(Alu::F2f16) if f.int_island(nd.src[0], 0) => fp32 = true,
            Kind::Alu(_) | Kind::Phi if nd.bits == 16 => {}
            /* a mediump uniform's component, read at a constant or a
             * run-time index (uni_m, uni_mf; uniidx_j's `fcols[fidx].ba`
             * beside `v_color.rg`: `.v4`); a highp one is fp32 (hp_uni:
             * `vec4(a.x, u.y, ..)` keeps a.x alone) */
            Kind::Uniform { .. } | Kind::UniformIdx { .. } if nd.bits == 16 => {}
            Kind::Uniform { .. } | Kind::UniformIdx { .. } if nd.bits == 32 => fp32 = true,
            /* case 89 */
            Kind::Alu(_) | Kind::Phi if nd.bits == 32 => fp32 = true,
            /* a texel of an fp16 look-up (tex_col: `vec4(texture2D(s,
             * a.xy).x, a.z, ..)` loads `.v4`) */
            Kind::Tex if nd.bits == 16 => {}
            /* a highp sampler's texel is fp32 (hp_tex: `vec4(a.x,
             * texture2D(s, t).x, ..)` keeps a.x and t) */
            Kind::Tex if nd.bits == 32 => fp32 = true,
            _ => unknown = true,
        }
    }
    match (unknown, fp32) {
        (true, _) => Err({ std::eprintln!("CFTRACE FsVaryingLoad {}:{}", file!(), line!()); MaliError::FsVaryingLoad }),
        (false, true) => Ok(false),
        /* a lowered colour: the lane keeps its varying whole through a
         * value whose `f2fmp` the link keeps, not through ones it undoes
         * ([`colour_keeps_whole`]) */
        (false, false) => colour_keeps_whole(m, f.ir_live, loc, all_read),
    }
}

/// The colour keeps a varying's `f2fmp` through the link (true), or takes
/// its lanes only through values whose conversion the link undoes
/// (false). gl_nir_opts runs before `nir_opt_varyings_bulk`
/// (gl_nir_linker.c:1441, :1524): `nir_lower_vars_to_ssa` makes a local
/// what was stored, the whole-identity folds remove `* 1.0` and `+ 0.0`
/// (nir_opt_algebraic.py:236-237, :292), copy propagation makes a vector
/// of one value's lanes a swizzle of it, `f2f32(f2fmp(a))` is `a` (:1991)
/// and DCE drops a dead tree. Each colour store is judged by the lanes it
/// writes, each followed through locals stored once in that lane,
/// swizzles and whole identities ([`ir_colour_lane`]); every answer is a
/// measured form (drm-shim references), anything else is refused
/// ([`MaliError::FsVaryingLoad`]) unless the colour reads every lane of
/// the varying (`all_read`: kept or not, the layout is the same):
/// - every lane written is this varying's: one swizzle of its `f2fmp`,
///   cancelled, the lanes read (fsload_bare1-4, fsload_cancel1-8,
///   fsload_cancel10-11, fsload_ctor1: `t.xy` of `vec4(a.xy, 0.5, 1.0)`);
/// - a lane of it beside a constant, another varying's lane or
///   gl_PointCoord: `f2f32` reads a vector, the `f2fmp` survives, whole
///   (fsload_v4_one, fsload_ctor3-5, cmp_axby, case 105's pointcoordvary);
/// - a lane that is unknown but reaches the varying beside a constant
///   (a local stored on several paths, `intloop_ifloop`'s `vec4(res.rgb,
///   1.0)`): the constant makes a vector all the same, whole.
///
/// A store that writes no lane of it is not followed, so a dead tree reads
/// nothing (fsload_cancel9).
pub(super) fn colour_keeps_whole(m: &Module<'_>, live: &[bool], loc: u8, all_read: bool) -> Result<bool, MaliError> {
    use ir::Op;
    let (mut whole, mut unsure) = (false, false);
    for (i, op) in m.instrs.iter().enumerate() {
        /* a store that a later one replaces is gone before the link
         * ([`ir_live`]; deqp_varyload_swz41's first two `gl_FragColor`s,
         * `i.qtsp * vec4(..)` and `vec4(c, b, bool(g), c)`: the last one's
         * `f.b` beside constants keeps `f` whole) */
        if live.get(i) == Some(&false) {
            continue;
        }
        let (src, mask) = match *op {
            Op::StoreOutput { slot: IoSlot::FragColor(_), src } => (src, 0xf),
            Op::StoreLocal { local, index: None, src, write_mask } if ir_colour_local(m, local) => (src, write_mask),
            _ => continue,
        };
        /* the colour's own local, stored by its parts above */
        if matches!(m.def(src.val), Some(&Op::LoadLocal { local, .. }) if ir_colour_local(m, local)) {
            continue;
        }
        let (mut mine, mut beside, mut reaching, mut other) = (false, false, false, false);
        let lane = |i: usize| ir_colour_lane(m, src.val, src.swizzle[i] & 3, 0);
        /* this varying's lanes in the colour's first pair and an indexed
         * uniform element's second word in its second, as declared
         * (sweep128_uniidxj: `vec4(v_color.rg, fcols[fidx].ba)` loads
         * `.v4`); any other place of such an element's lane has no
         * reference */
        let beside_element = mask == 0xf
            && (0..2).all(|i| lane(i) == ColourLane::Varying(loc))
            && (2..4).all(|i| lane(i) == ColourLane::UniformIdx(i as u8));
        for i in (0..4).filter(|&i| mask & 1 << i != 0) {
            match lane(i) {
                ColourLane::Varying(l) if l == loc => mine = true,
                ColourLane::Varying(_) | ColourLane::Const | ColourLane::PointCoord => beside = true,
                ColourLane::UniformIdx(_) if beside_element => beside = true,
                ColourLane::UniformIdx(_) => other = true,
                ColourLane::Unknown(reach) if reach & 1 << (loc & 31) != 0 => reaching = true,
                ColourLane::Unknown(_) => other = true,
            }
        }
        if !mine && !reaching {
            continue;
        }
        if beside {
            whole = true;
        } else if mine && !reaching && !other {
            /* the varying's lanes alone: cancelled at the link */
        } else {
            /* beside a value of no measured kind (an operation, a uniform,
             * a texel: uniidx_j), or an unknown lane of it alone */
            unsure = true;
        }
    }
    if whole {
        Ok(true)
    } else if unsure && !all_read {
        Err(MaliError::FsVaryingLoad)
    } else {
        Ok(false)
    }
}

/// What one lane of a colour store holds ([`ir_colour_lane`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ColourLane {
    /// A lane of the varying at this location.
    Varying(u8),
    Const,
    PointCoord,
    /// This lane of a uniform array's element read at a run-time index
    /// (mediump: `kept_whole` answers a highp one before).
    UniformIdx(u8),
    /// Another value: the varying locations it may read (all of them when
    /// not known).
    Unknown(u32),
}

/// Lane `c` of value `v`, followed through locals with one store of that
/// lane, swizzles and whole identities ([`ir_whole_identity`]). A value of
/// a kind no reference names is [`ColourLane::Unknown`] with the varyings
/// it reads.
pub(super) fn ir_colour_lane(m: &Module<'_>, v: ir::ValueId, c: u8, depth: u8) -> ColourLane {
    if depth > 32 {
        return ColourLane::Unknown(u32::MAX);
    }
    match m.def(v) {
        Some(&ir::Op::LoadInput { slot: IoSlot::Varying(l), .. }) => ColourLane::Varying(l),
        Some(&ir::Op::LoadInput { slot: IoSlot::PointCoord, .. }) => ColourLane::PointCoord,
        Some(&ir::Op::ConstF32(_)) => ColourLane::Const,
        /* a constant expression of ints and bools, whatever its other
         * lanes read (deqp_varyload_swz41's `vec3(c, b, a).b`, the
         * constant `a`, and its `int(d)` of a `const bool`): GLSL's
         * front end makes it a constant */
        Some(&ir::Op::Alu(..) | &ir::Op::ConstI32(_) | &ir::Op::ConstBool(_))
            if super::super::nir::ir_const_lane(m, v, usize::from(c & 3), 0).is_some() =>
        {
            ColourLane::Const
        }
        Some(&ir::Op::LoadUniformIdx { .. }) => ColourLane::UniformIdx(c),
        Some(&ir::Op::LoadLocal { local, index: None, .. }) if !ir_colour_local(m, local) => {
            let mut stores = m.instrs.iter().filter_map(|op| match *op {
                ir::Op::StoreLocal { local: l, index: None, src, write_mask }
                    if l == local && write_mask & 1 << c != 0 =>
                {
                    Some(src)
                }
                _ => None,
            });
            match (stores.next(), stores.next()) {
                (Some(s), None) => ir_colour_lane(m, s.val, s.swizzle[c as usize & 3] & 3, depth + 1),
                _ => ColourLane::Unknown(ir_reach(m, v, &mut 0, 0)),
            }
        }
        Some(&ir::Op::Alu(a, s)) => match ir_whole_identity(m, a, &s, width_of(m, v)) {
            Some(o) => ir_colour_lane(m, o.val, o.swizzle[c as usize & 3] & 3, depth + 1),
            None => ColourLane::Unknown(ir_reach(m, v, &mut 0, 0)),
        },
        _ => ColourLane::Unknown(ir_reach(m, v, &mut 0, 0)),
    }
}

/// The varying locations value `v` reads, through every store of a local.
pub(super) fn ir_reach(m: &Module<'_>, v: ir::ValueId, seen: &mut u64, depth: u8) -> u32 {
    if depth > 32 {
        return u32::MAX;
    }
    match m.def(v) {
        Some(&ir::Op::LoadInput { slot: IoSlot::Varying(l), .. }) => 1 << (l & 31),
        Some(&ir::Op::LoadLocal { local, .. }) => {
            if *seen >> (local.0 & 63) & 1 != 0 {
                return 0;
            }
            *seen |= 1 << (local.0 & 63);
            let mut r = 0;
            for op in m.instrs {
                if let ir::Op::StoreLocal { local: l, src, .. } = *op {
                    if l == local {
                        r |= ir_reach(m, src.val, seen, depth + 1);
                    }
                }
            }
            r
        }
        Some(&ir::Op::Alu(a, s)) => s[..a.arity()].iter().fold(0, |r, x| r | ir_reach(m, x.val, seen, depth + 1)),
        _ => 0,
    }
}

/// Local `l` is the colour's own (`gl_FragColor` written by parts, an ES
/// 3.00 output): its stores are the colour's ([`colour_keeps_whole`]).
pub(super) fn ir_colour_local(m: &Module<'_>, l: ir::LocalId) -> bool {
    m.locals.get(l.0 as usize).is_some_and(|d| {
        d.name == "gl_FragColor" || m.outputs.iter().any(|o| o.kind == IoKind::Colour && o.name == d.name)
    })
}

/// The lanes of the IR value `id`: the exact width where the front end
/// records one ([`ir::Module::lanes_of`]: a built-in's steps, an increment's
/// sum, a conversion, whose `comps` is the blanket four: `smoothstep` of a
/// float is 1 lane, `abs` of a `vec3` 3), `comps` elsewhere. Every width
/// the walk reads is this one, 1 to 4: a lane past it has no value.
pub(super) fn width_of(m: &Module<'_>, id: ir::ValueId) -> usize {
    usize::from(m.lanes_of(id).unwrap_or_else(|| m.comps_of(id)))
}

/// The operand a whole identity leaves of `a` over `s` (`w` lanes): the
/// other source of a `* 1.0`, or of a `+ 0.0` or `+ -0.0` with one sign of
/// zero on every lane (nir_opt_algebraic.py:236-237, :292; nir_search.c
/// :260-286, the sign of zero checked per lane, :282-285).
pub(super) fn ir_whole_identity(m: &Module<'_>, a: AluOp, s: &[ir::Src; 3], w: usize) -> Option<ir::Src> {
    let bits: &[u32] = match a {
        AluOp::Fmul => &[F32_ONE],
        AluOp::Fadd => &[0, F32_NEG_ZERO],
        _ => return None,
    };
    let konst = |v: ir::ValueId, swz: &[u8], b: u32| match m.def(v) {
        Some(ir::Op::ConstF32(c)) => swz.iter().all(|&i| c.get(i as usize & 3) == Some(&b)),
        _ => false,
    };
    (0..2).find_map(|k| {
        let c = &s[k].swizzle[..w.clamp(1, 4)];
        bits.iter().any(|&b| konst(s[k].val, c, b)).then_some(s[1 - k])
    })
}

/// `gl_type` names a float varying: a scalar, a vector or a matrix's
/// column (an integer one is not lowered, [`kept_whole`]).
pub(super) fn is_float_varying(gl_type: u16) -> bool {
    use crate::gl::consts as gl;
    let t = gl_type as u32;
    matches!(t, gl::GL_FLOAT | gl::GL_FLOAT_VEC2 | gl::GL_FLOAT_VEC3 | gl::GL_FLOAT_VEC4) || is_matrix(gl_type)
}

/// The varyings the colour reads, laid out and compacted as Mesa's link
/// does, the slots read loaded in the order of their first reads
/// (docs/notes/mali-partial-varyings.md, "The lanes the link keeps"). The
/// layout takes them in declaration order, or in the program's vertex
/// shader's order when the link compiled this shader for it (`order`,
/// link.rs `VaryingOrder`: Mesa's fragment shader has the vertex shader's
/// layout).
pub fn layout(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    order: Option<super::super::link::VaryingOrder>,
) -> Result<(), MaliError> {
    /* colour outputs, one a render target; those past location 0 a
     * `vec4` as output 0 is ([`Fs::targets`]) */
    let first = m.outputs.iter().find(|o| o.kind == IoKind::Colour && o.location == 0);
    let target = |o: &ir::IoDecl<'_>| {
        o.kind == IoKind::Colour
            && (o.location == 0
                || ((o.location as usize) < MAX_TARGETS
                    && o.components == 4
                    && first.is_some_and(|z| z.gl_type == o.gl_type && z.components == 4)))
    };
    if !m.outputs.iter().all(target) {
        return Err({ std::eprintln!("CFTRACE FragOutput {}:{}", file!(), line!()); MaliError::FragOutput });
    }
    let c = f.colour.ok_or(MaliError::NoColour)?;
    if c.contains(&Val::Undef) {
        return Err({ std::eprintln!("CFTRACE ColourForm {}:{}", file!(), line!()); MaliError::ColourForm });
    }
    f.mat_col = 0;
    f.arr_el = 0;
    for d in m.inputs.iter().filter(|d| d.kind == IoKind::Varying) {
        /* (a matrix's columns are named `v[1]`, ... too, with the
         * matrix's type: [`Fs::mat_col`]) */
        if d.name.ends_with(']') && super::super::glsl::columns(d.gl_type) == 1 {
            f.arr_el |= 1u32.checked_shl(u32::from(d.location)).unwrap_or(0);
        }
        for col in 1..super::super::glsl::columns(d.gl_type) {
            f.mat_col |= 1u32.checked_shl(u32::from(d.location) + u32::from(col)).unwrap_or(0);
        }
    }
    /* a further target's lanes are uniform words and constants, which
     * load nothing and compute nothing (fsout_55_es3mrt, fsout_106_mrt3);
     * a computed one has no reference of where Mesa puts its code */
    let leaf = |v: &Val| match *v {
        Val::Const(_) => true,
        Val::Lane(n, _) => matches!(f.nir.nodes[n as usize].kind, Kind::Uniform { .. }),
        _ => false,
    };
    if !targets(f).all(|(_, t)| t.iter().all(leaf)) {
        return Err({ std::eprintln!("CFTRACE FragOutput {}:{}", file!(), line!()); MaliError::FragOutput });
    }
    /* what the program reads: the colour's lanes, each `if`'s condition
     * and each discard's, and the fp16 bias of a look-up these read (no
     * source of the look-up's node, [`bias_fp16`]) */
    let mut roots = [Val::Undef; 4 + nir::MAX_IFS + MAX_DISCARDS + MAX_LOOK_UPS];
    roots[..4].copy_from_slice(&c);
    let mut nroots = 4;
    for r in f.nir.live_ifs() {
        roots[nroots] = r.cond;
        nroots += 1;
    }
    for id in f.nir.discards() {
        roots[nroots] = f.nir.nodes[id as usize].src[0];
        nroots += 1;
    }
    let read_by = nroots;
    for t in &f.look_ups[..f.nlook] {
        let live = (0..4).any(|k| roots[..read_by].iter().any(|&r| reaches(f, r, Val::Lane(t.node, k))));
        if live && bias_fp16(f, t.bias) {
            roots[nroots] = t.bias;
            nroots += 1;
        }
    }
    let roots = &roots[..nroots];
    let c = roots;
    /* gl_FragCoord's w (`load_frag_coord_w`), and a mediump shader's z,
     * are not lowered */
    if let Some(zw) = f.frag_zw {
        if (0..2).any(|k| c.iter().any(|&root| reaches(f, root, Val::Lane(zw, k)))) {
            return Err({ std::eprintln!("CFTRACE SpecialInput {}:{}", file!(), line!()); MaliError::SpecialInput });
        }
    }
    let mut read = [0u8; MAX_VARYINGS];
    let mut whole = [false; MAX_VARYINGS];
    let (mut pcoord, mut fz) = (false, false);
    /* the inputs the walk loaded: each varying location, gl_PointCoord
     * and gl_FragCoord.z */
    let locs = (0..MAX_VARYINGS as u8).filter(|&l| f.inputs[l as usize].is_some());
    for loc in locs.chain(f.pcoord.map(|_| POINT_COORD)).chain(f.fz.map(|_| FRAG_Z)) {
        let node = match loc {
            POINT_COORD => f.pcoord,
            FRAG_Z => f.fz,
            _ => f.inputs[loc as usize],
        };
        let Some(node) = node else { continue };
        for comp in 0..4u8 {
            /* a lane a product by ±0.0 read that the walk folded to its
             * constant is read: Mesa keeps that product and loads it
             * ([`Fs::zero_kept`]) */
            let kept = (loc as usize) < MAX_VARYINGS && f.zero_kept[loc as usize] >> comp & 1 != 0;
            let reached = kept || c.iter().any(|&root| reaches(f, root, Val::Lane(node, comp)));
            match loc {
                POINT_COORD => pcoord |= reached,
                FRAG_Z => fz |= reached,
                _ if reached => *read.get_mut(loc as usize).ok_or(MaliError::VaryingLocation)? |= 1 << comp,
                _ => {}
            }
        }
        /* a varying a dot product reads is read whole: the link sees the
         * `fdot`'s vector source, not its lanes (measured: `dot(v.xy,
         * vec2(2.0, 3.0))` keeps all four lanes of v, pan_shc-out/
         * s4_motion_dot.json, where `v.x * 2.0 + v.y * 3.0` keeps two) */
        if (loc as usize) < MAX_VARYINGS && read[loc as usize] != 0 {
            let order = &f.nir.order[..f.nir.len];
            whole[loc as usize] = order.iter().any(|&id| {
                let nd = f.nir.nodes[id as usize];
                f.is_dot_node(m, id)
                    && nd.src.iter().any(|s| matches!(*s, Val::Lane(n, _) if n == node))
                    && c.iter().any(|&root| reaches(f, root, Val::Lane(id, 0)))
            });
            /* and one GLSL's `lower_precision` converts whole before the
             * link ([`kept_whole`]) */
            let comps = m.inputs.iter().find(|d| d.kind == IoKind::Varying && d.location == loc).map(|d| d.components);
            let all_read = comps.is_some_and(|n| read[loc as usize] == (1u8 << n.min(4)) - 1);
            whole[loc as usize] |= kept_whole(f, m, loc, node, c, all_read)?;
        }
    }
    /* the texels the colour reads of each look-up; one it reads reads its
     * coordinate's two lanes (Mesa's DCE takes one the colour does not read) */
    for j in 0..f.nlook {
        let n = f.look_ups[j].node;
        let lanes = (0..4u8).filter(|&k| c.iter().any(|&root| reaches(f, root, Val::Lane(n, k))));
        f.look_ups[j].lanes = lanes.fold(0, |m, k| m | 1 << k);
        if let (true, TexCoord::Varying(loc)) = (f.look_ups[j].live(), f.look_ups[j].coord) {
            *read.get_mut(loc as usize).ok_or(MaliError::VaryingLocation)? |= 0b11;
        }
        /* and a varying bias's lanes, no source of the look-up's node
         * ([`bias_raw_lanes`]) */
        let raw = if f.look_ups[j].live() { bias_raw_lanes(f, f.look_ups[j].bias) } else { [None; 2] };
        for (loc, k) in raw.into_iter().flatten() {
            *read.get_mut(loc as usize).ok_or(MaliError::VaryingLocation)? |= 1 << k;
        }
    }
    /* a size query the colour reads a lane of ([`SizeQuery::live`]) */
    for k in 0..f.nsizes {
        let outs = f.sizes[k].out;
        f.sizes[k].live = outs.iter().any(|&o| o != Val::Undef && c.iter().any(|&root| reaches(f, root, o)));
    }
    /* the descriptor index of each: its sampler's rank among the samplers
     * the program reads (a look-up's, a size query's: texmore_46 reads
     * `tex` at 0 and `arr` at 1 with no look-up), by binding (the
     * declaration order; [`TEX_INDEX`]) */
    let read_sampler = |f: &Fs<'_>, x: u8| {
        f.look_ups().iter().any(|t| t.live() && t.sampler == x)
            || f.sizes[..f.nsizes].iter().any(|q| q.live && q.sampler == x)
    };
    for j in 0..f.nlook {
        let b = f.look_ups[j].sampler;
        f.look_ups[j].index = (0..b).filter(|&x| read_sampler(f, x)).count() as u8;
    }
    for k in 0..f.nsizes {
        let b = f.sizes[k].sampler;
        f.sizes[k].index = (0..b).filter(|&x| read_sampler(f, x)).count() as u8;
    }
    let decls = m.inputs.iter().filter(|d| d.kind == IoKind::Varying && read.get(d.location as usize) > Some(&0));
    /* a declared varying the colour reads no lane of: Mesa's link removes
     * it from the vertex shader too (deqp_misc_cmp_ine0_hp keeps no
     * varying program), so the vertex shader is built for the reads */
    f.compacted |= m.inputs.iter().any(|d| d.kind == IoKind::Varying && read.get(d.location as usize) == Some(&0));
    for d in decls.clone() {
        /* a `flat` one is loaded `.src_flat32` (intbool_89_flatlast) */
        if d.interp != ir::INTERP_SMOOTH && d.interp != ir::INTERP_FLAT {
            return Err({ std::eprintln!("CFTRACE Interpolation {}:{}", file!(), line!()); MaliError::Interpolation });
        }
    }
    /* (rank, location, components): a stable insertion by the vertex rank */
    let mut by = [(0u8, 0u8, 0u8, 0u16); MAX_VARYINGS];
    let mut nd = 0;
    for d in decls {
        let rank = order.map_or(0, |o| o.rank(d.location));
        if nd >= MAX_VARYINGS {
            return Err({ std::eprintln!("CFTRACE VaryingLocation {}:{}", file!(), line!()); MaliError::VaryingLocation });
        }
        let at = by[..nd].iter().position(|x| x.0 > rank).unwrap_or(nd);
        by.copy_within(at..nd, at + 1);
        by[at] = (rank, d.location, d.components, d.gl_type);
        nd += 1;
        if let Some(c) = f.var_comps.get_mut(d.location as usize) {
            *c = if is_float_varying(d.gl_type) { d.components } else { 0 };
        }
    }
    let mut lay = [VaryingAt { location: 0, comps: 0, offset: 0 }; MAX_VARYINGS];
    let n = generic_layout(by[..nd].iter().map(|&(_, l, c, t)| (l, c, t)), &mut lay)?;
    /* `compact_varyings` (nir_opt_varyings.c:5491-5560, `fs_assign_slots`
     * in scalar slot order): every lane the link keeps, in layout order,
     * takes the next scalar slot from VAR0; a vertex shader's constant
     * lane is not one, the link propagates it into this shader */
    /* each 16-byte slot's lanes, and those of them the program reads */
    let (mut held, mut used) = ([0u8; MAX_VARYINGS], [0u8; MAX_VARYINGS]);
    /* each slot's first read: the first read of a varying with a lane read
     * there (`nir_opt_move` puts a load before its first use,
     * bifrost_nir.c:381; v3x_v3z_p3 loads q.yz before p.xyz,q.x, whose
     * q.x no one reads), the earlier slot first where they are equal (the
     * conversions of a vector, in lane order, nir_lower_alu_width) */
    let mut first_read = [u32::MAX; MAX_VARYINGS];
    /* each kept lane's class in scalar slot order, `(location, lane,
     * convergent)` (the vertex shader's uniform-only lanes,
     * [`super::super::link::VaryingConsts::flat`]), which [`super::super::nir::fill`]
     * packs as the vertex shader does; and whether a declared `flat` lane
     * stands beside an interpolated one, a layout no reference draws */
    let mut classes = [(0u8, 0u8, false); 4 * MAX_VARYINGS];
    let mut nclasses = 0;
    let (mut declared_flat, mut smooth) = (false, false);
    /* the lanes laid out, by the first vertex lane of their value
     * (`deduplicate_outputs`, nir_opt_varyings.c:3253-3420, in scalar slot
     * order: the first kept, the others read from it; fsload_dup_swz's
     * q.x is p.y): (that lane, its index in `classes`) */
    let mut placed = [(((0u8, 0u8), 0u8), 0usize); 4 * MAX_VARYINGS];
    let mut nplaced = 0;
    /* each varying's lanes: the index in `classes` of the lane that holds
     * it (its own, or the equal one laid out first) */
    let mut lane_class = [[None::<usize>; 4]; MAX_VARYINGS];
    let (mut keeps, mut starts) = ([0u8; MAX_VARYINGS], [0u16; MAX_VARYINGS]);
    for (j, at) in lay[..n].iter().enumerate() {
        let loc = at.location as usize & 15;
        starts[j] = nclasses as u16;
        let mut keep = if whole[loc] {
            let konst = |c: u8| f.prec.consts.get(at.location, c).is_some();
            (0..at.comps).filter(|&c| !konst(c)).fold(read[loc], |m, c| m | 1 << c)
        } else {
            read[loc]
        };
        for comp in 0..at.comps {
            if keep & (1 << comp) == 0 {
                continue;
            }
            /* within one interpolation qualifier (`get_input_qualifier`'s
             * tables, nir_opt_varyings.c:3042-3136, 3298-3305: b12's flat q
             * beside the smooth p, both a_a.xy, stays apart) */
            let interp = m.inputs.iter().find(|d| d.kind == IoKind::Varying && d.location == at.location);
            let interp = interp.map_or(ir::INTERP_SMOOTH, |d| d.interp);
            let class = (f.prec.consts.class(at.location, comp), interp);
            if let Some(&(_, i)) = placed[..nplaced].iter().find(|x| x.0 == class) {
                /* a lane equal to one laid out: read from it, not stored */
                keep &= !(1 << comp);
                lane_class[j][comp as usize] = Some(i);
                continue;
            }
            let declared = m
                .inputs
                .iter()
                .any(|d| d.kind == IoKind::Varying && d.location == at.location && d.interp == ir::INTERP_FLAT);
            let convergent = f.prec.consts.flat(at.location, comp);
            if declared {
                declared_flat = true;
            } else {
                smooth = true;
            }
            *classes.get_mut(nclasses).ok_or(MaliError::VaryingLocation)? = (at.location, comp, convergent);
            *placed.get_mut(nplaced).ok_or(MaliError::VaryingLocation)? = (class, nclasses);
            lane_class[j][comp as usize] = Some(nclasses);
            nplaced += 1;
            nclasses += 1;
        }
        keeps[j] = keep;
    }
    /* each kept lane's word, the vertex shader's ([`super::super::nir::fill`]) */
    let mut words = [0u8; 4 * MAX_VARYINGS];
    let filled = super::super::nir::fill(&classes[..nclasses], &mut words)?.count_ones() as usize;
    for (j, at) in lay[..n].iter().enumerate() {
        let loc = at.location as usize & 15;
        let full = (1u8 << at.comps) - 1;
        let keep = keeps[j];
        for comp in 0..at.comps {
            let Some(i) = lane_class[j][comp as usize] else { continue };
            let w = words[i];
            let (slot, lane) = ((w / 4) as usize, w % 4);
            if keep & (1 << comp) != 0 {
                *held.get_mut(slot).ok_or(MaliError::VaryingLocation)? |= 1 << lane;
            }
            if read[loc] & (1 << comp) != 0 {
                *used.get_mut(slot).ok_or(MaliError::VaryingLocation)? |= 1 << lane;
                /* a matrix's columns are one variable, read where its
                 * first column is (deqp_opform_matneg_mat3: the three
                 * loads of `-v_mat3` and their conversions before the
                 * first negation's `MKVEC.v2i16 r5, r1.h1, r2.h0`) */
                let base = f.mat_base(loc as u8);
                let var = (0..MAX_VARYINGS).filter(|&x| f.mat_base(x as u8) == base).map(|x| f.var_key[x]).min();
                first_read[slot] = first_read[slot].min(var.unwrap_or(f.var_key[loc]));
                f.lane_of[loc][comp as usize] = Some((slot as u8, lane));
            }
        }
        f.compacted |= keep != full;
        /* one record per run of its words ([`super::super::nir::runs`]); a
         * varying no lane of which is kept, one of no component */
        let own: [Option<u8>; 4] =
            core::array::from_fn(|c| (keep & (1 << c) != 0).then(|| lane_class[j][c].map(|i| words[i])).flatten());
        let (runs, nruns) = super::super::nir::runs(own);
        if nruns == 0 {
            *f.reads.get_mut(f.nreads).ok_or(MaliError::VaryingLocation)? =
                FsRead { location: at.location, mask: 0, offset: 4 * starts[j] };
            f.nreads += 1;
        }
        for &(offset, mask) in &runs[..nruns] {
            *f.reads.get_mut(f.nreads).ok_or(MaliError::VaryingLocation)? =
                FsRead { location: at.location, mask, offset };
            f.nreads += 1;
        }
    }
    let s = nclasses as u16;
    if declared_flat && smooth {
        return Err({ std::eprintln!("CFTRACE VaryingNotFromAttribute {}:{}", file!(), line!()); MaliError::VaryingNotFromAttribute });
    }
    /* the scalar slots from which the lanes are flat: every one with no
     * interpolated lane, else those past the interpolated vec4s the
     * convergent lanes fill ([`super::super::nir::fill`]) */
    let interp = classes[..nclasses].iter().filter(|l| !l.2).count();
    let flat_from = if declared_flat || interp == 0 { 0 } else { interp + filled };
    /* a slot is loaded when the program reads a lane of it, at the width
     * the link left it (`nir_unlower_io_to_vars` makes one variable of the
     * slot's lanes, loaded whole; `pan_nir_lower_fs_inputs` loads
     * `component + num_components`, pan_nir_lower_fs_inputs.c:52-69, and no
     * pass shrinks it before: v3x_v3z_p3's `.v4` of which p.x alone is
     * read); a slot no one reads is not loaded (`nir_opt_dce`), though the
     * vertex shader stores it (v3x_v3x_p1) */
    let rank = compare_slot_rank(f, m);
    let mut slots = [FsVarying::NONE; MAX_VARYINGS];
    let mut nslots = 0;
    for slot in 0..s.div_ceil(4) as usize {
        if used[slot] == 0 {
            continue;
        }
        let mut v = FsVarying::new(slot as u8, held[slot].count_ones() as u8, 16 * slot as u16, first_read[slot]);
        v.flat = 4 * slot >= flat_from && (declared_flat || nclasses > interp);
        v.whole = used[slot] != held[slot];
        slots[nslots] = v;
        nslots += 1;
    }
    /* gl_PointCoord is loaded as its two lanes, of which the colour may
     * read one (pcv_c: `LD_VAR_SPECIAL.v2` for `gl_PointCoord.x`) */
    let mut pc = FsVarying::new(POINT_COORD, 2, 0, f.pcoord_key);
    pc.whole = true;
    let z = FsVarying::new(FRAG_Z, 1, 0, f.fz_key);
    for v in slots[..nslots].iter().copied().chain(pcoord.then_some(pc)).chain(fz.then_some(z)) {
        if f.nvar >= MAX_VARYINGS {
            return Err({ std::eprintln!("CFTRACE VaryingLocation {}:{}", file!(), line!()); MaliError::VaryingLocation });
        }
        /* equal first reads: the earlier slot first, or where only
         * compares read the slots, the slot the first compare reads first
         * ([`compare_slot_rank`]) */
        let r = |x: &FsVarying| match rank {
            Some(rk) if x.location < POINT_COORD => rk.get(x.location as usize).copied().unwrap_or(u8::MAX),
            _ => 0,
        };
        let k = f.varyings[..f.nvar]
            .iter()
            .position(|x| x.key() > v.key() || (x.key() == v.key() && r(x) > r(&v)))
            .unwrap_or(f.nvar);
        f.varyings.copy_within(k..f.nvar, k + 1);
        f.varyings[k] = v;
        f.nvar += 1;
    }
    /* the coordinate is the first two lanes of one load, read as fp32 (a
     * load of its own, or the first of a packed slot: femtovg's ftcoord
     * before fpos, fvg_fill_color_glyph_nodiscard.expect.json's
     * `LD_VAR_BUF_IMM ... .v4 @r0:r1:r2:r3` then `TEX_SINGLE ... @r0:r1`) */
    for j in 0..f.nlook {
        if let (true, TexCoord::Varying(loc)) = (f.look_ups[j].live(), f.look_ups[j].coord) {
            let ((k, x), (k1, y)) = (index(f, loc, 0)?, index(f, loc, 1)?);
            /* or lanes 2 and 3 of a slot the link packed two vec2
             * varyings in (`compact_varyings`; gm2_fclane_2's `t0` and `t1`,
             * `LD_VAR_BUF_IMM ... .v4 @r4:r5:r6:r7` then `TEX_SINGLE ...
             * @r6:r7, @r6:r7` and `TEX_SINGLE ... @r4:r5, @r4:r5`) */
            /* or lanes 1 and 2 of a slot whose lane 0 another varying
             * took (`nir_opt_varyings`: the texture scene's 425b, Color's
             * three equal lanes one component and its constant alpha gone,
             * `LD_VAR_BUF_IMM ... .v3 @r0:r1:r2`, then `MOV.i32 r4, r1^`,
             * `MOV.i32 r5, r2^` into the staging pair: gm2_tc425_1;
             * docs/notes/mali-texcoord-varyings.md). In a highp shader
             * Mesa keeps the lowp sampler's texel at fp16 (gm2_tc425_2),
             * which this walk does not: no form there yet */
            let mid = (x, y) == (1, 2) && !f.prec.highp;
            if k != k1 || !(matches!((x, y), (0, 1) | (2, 3)) || mid) {
                return Err({ std::eprintln!("CFTRACE TexCoord {}:{}", file!(), line!()); MaliError::TexCoord });
            }
            f.look_ups[j].load = Some(k);
            f.look_ups[j].load_lane = x;
        }
    }
    Ok(())
}

/// `gl_type` names a float matrix (a varying declared once per column).
pub(super) fn is_matrix(gl_type: u16) -> bool {
    use crate::gl::consts as gl;
    let t = gl_type as u32;
    (gl::GL_FLOAT_MAT2..=gl::GL_FLOAT_MAT4).contains(&t) || (gl::GL_FLOAT_MAT2x3..=gl::GL_FLOAT_MAT4x3).contains(&t)
}

/// Lane `c` of the input at `loc` has a slot in the layout ([`index`]
/// finds it): the layout places only the lanes a root reads, so a lane of a
/// pair the colour reads one lane of (`(m + w).zwx`'s y) has none.
pub(super) fn placed(f: &Fs<'_>, loc: u8, c: u8) -> bool {
    loc == POINT_COORD || loc == FRAG_Z || f.lane_of.get(loc as usize).is_some_and(|x| x[c as usize & 3].is_some())
}

/// Lane `c` of the input at `loc`: its load's index and its lane there.
pub(super) fn index(f: &Fs<'_>, loc: u8, c: u8) -> Result<(u8, u8), MaliError> {
    let (slot, lane) = if loc == POINT_COORD || loc == FRAG_Z {
        (loc, c)
    } else {
        f.lane_of.get(loc as usize).and_then(|x| x[c as usize & 3]).ok_or(MaliError::Defect(Defect::IrIndex))?
    };
    let i = f.varyings[..f.nvar].iter().position(|v| v.location == slot);
    i.map(|i| (i as u8, lane)).ok_or(MaliError::Defect(Defect::IrIndex))
}
