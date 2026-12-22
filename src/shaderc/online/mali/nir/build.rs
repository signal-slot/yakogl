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
//! The build of a vertex shader ([`build`]).

use super::*;

/// Build the program of a vertex shader. `reads`: the fragment shader's
/// reads of the program (location, component mask), when the vertex shader
/// is built for one: then only those components are stored, compacted as
/// Mesa's link does ([`compact_layout`]); `moved`: the fragment shader's
/// expressions the link moves here (motion.rs), computed before the
/// stores and stored in their lanes; `fp16`: the uniforms declared mediump
/// or lowp ([`fp16_uniform`]).
pub fn build<'s>(
    m: &Module<'_>,
    scratch: &Arena<'s>,
    reads: Option<&[(u8, u8)]>,
    moved: &[super::super::motion::Moved],
    fp16: &dyn Fn(&str) -> bool,
) -> Result<Nir<'s>, MaliError> {
    /* a shader alone whose only refusal is a kept-flat constant lane
     * beside an interpolated lane (the pair check at the end of [`walk`]):
     * no fragment shader has asked for both yet, and the program's vertex
     * shader is built again for its fragment shader's reads, where the
     * check stays ([`walk`]'s `pair`). The shader object's own record is
     * the build for a fragment shader that reads nothing, as the link's
     * constant pass takes it (mod.rs `lowered_vs_constants`;
     * deqp_posvaryres_rnd_scalar15, whose fragment shader reads `e` alone:
     * its four lanes flat).
     *
     * A walk whose program is not kept gives its scratch back before the
     * next one: each holds the node table and its per-node tables (about
     * 727 KB at MAX_NODES 2048), and three of them left behind took the
     * arena's 4 MiB before the register allocation could have its tables
     * (dEQP random.all_features.vertex.62, tests/mali_vs62_scratch.rs) */
    let mark = scratch.used();
    let mut walked = walk(m, scratch, reads, moved, fp16, false, true);
    let mut reads = reads;
    if reads.is_none() && matches!(walked, Err(MaliError::VaryingNotFromAttribute)) {
        // SAFETY: nothing the refused walk made is referred to any more:
        // its refusal is a value (here and for the probe's verdict below).
        unsafe { scratch.reset_to(mark) };
        let alone = walk(m, scratch, None, moved, fp16, false, false).is_ok();
        unsafe { scratch.reset_to(mark) };
        if alone {
            walked = walk(m, scratch, Some(&[]), moved, fp16, false, true);
            reads = Some(&[][..]);
        }
    }
    let mut vs = walked?;
    /* a side over the GL front end's peephole limit that bifrost's limit
     * flattens ([`vs_side_at`]), or an `if` the walk folds (Mesa's
     * `nir_opt_dead_cf`), stays refused as before bifrost's limit was
     * taken where the program then differs from Mesa's for a cause outside
     * control flow (route.sh compare rule 2), until its fold is Mesa's.
     * Here, after the walk, so that its own refusals come first: a fold of
     * the vertex shader's ([`vs_fold_differs`]). (A varying lane the dropped
     * side computes and the kept side leaves a link constant was refused
     * here until the fragment fold negated a link constant times -1.0 as
     * Mesa's `fneg` does, conditionals.combined.10.) */
    if vs_if_over_gl(m, m.body) && vs_fold_differs(m) {
        return Err(MaliError::ControlFlow);
    }
    vs.counted = vs.inputs_read()?;
    /* Mesa numbers the attribute locations a load still reads where its
     * IR is vectors (`nir_recompute_io_bases` at the end of
     * `nir_lower_io_passes` and of `nir_opt_varyings_bulk`); the back end
     * scalarises later (`bi_optimize_loop`'s `nir_lower_alu_width`) and
     * its `nir_opt_algebraic` may then remove a load, whose location stays
     * counted. The walk is per lane, so when it made such a fold
     * ([`vs_fmul`]) the locations are those of a second walk without it,
     * whose loads are a superset of the first's (it keeps a node where the
     * first folds one). A second walk that refuses is a form not
     * modelled. Mesa's link (`nir_opt_varyings`, on the vectors) keeps a
     * varying lane such a fold makes a constant computed and its location
     * counted: the lane is stored (below) and the numbering is the second
     * walk's (dEQP 1405_0's `vec4(.., d, ..) * vec4(.., -0.0, b, a)`,
     * `d`). A lane the fold makes a lane of uniforms or equal to another
     * is a form not modelled where the numbering depends on it: such a
     * lane of the second walk reads a location no output lane of the
     * first reads, each lane as if the fragment shader read it
     * ([`Nir::lane_inputs`], [`Nir::output_inputs`]: the link's constant
     * pass reads none). Where it does not, the first walk stands as it is,
     * as without the second (the factor a uniform, dEQP
     * basic_expression.vertex.12's `d`, or an attribute read in another
     * lane) */
    if vs.late_fold {
        /* a shader alone stores the lanes the first walk does not make
         * constant, whatever the second makes of them */
        let own = vs.own_reads;
        let reads = match (reads, &own) {
            (None, Some((own, n))) => Some(&own[..*n]),
            _ => reads,
        };
        /* the numbering walk is read for values only (its locations, its
         * link constants and each lane's inputs), and gives its scratch
         * back after them, as the walks above */
        let mark = scratch.used();
        let counted = {
            let numbered = walk(m, scratch, reads, moved, fp16, true, true).map_err(|e| match e {
                MaliError::OutOfScratch => e,
                _ => MaliError::AttributeNumbering,
            })?;
            let counted = numbered.inputs_read()?;
            if vs.counted & !counted != 0 {
                return Err(MaliError::Defect(Defect::IrIndex));
            }
            /* a lane the fold makes a constant is no constant to the link
             * (it runs before the back end's fold): Mesa stores it computed,
             * and the fragment shader loads it (gm2_arithconst_4's `diffuse *
             * Albedo.rgb` of `Albedo = vec4(0.0, 0.0, 1.0, 1.0)`: `IADD_IMM.i32
             * r1, 0x0, #0x0` stored into lanes 0 and 1, the `.v3` load). Such a
             * lane keeps the numbering walk's locations even where no other
             * output lane reads them: deqp_attrnum_be_v19's `e.z * b` of `e.z`
             * 0.0, `IADD_IMM.i32 r4, 0x0, #0x0` stored, `b` counted and not
             * loaded, `d` at index 2. A lane the fold makes a lane of uniforms
             * or equal to another, where the numbering depends on it, stays
             * refused: Mesa stores it computed and smooth (a `MOV` of the
             * uniform, the equal lane a store of its own), which this build
             * does not make */
            let mut depends = 0u64;
            for o in m.outputs.iter().filter(|o| o.kind == IoKind::Varying) {
                for c in 0..o.components.min(4) {
                    let (l, k) = (o.location, &numbered.consts);
                    if vs.consts.get(l, c).is_some() && k.get(l, c).is_none() && !k.flat(l, c) {
                        vs.consts.remove(l, c);
                        continue;
                    }
                    let link = |k: &super::super::link::VaryingConsts| (k.get(l, c), k.flat(l, c), k.class(l, c));
                    if link(&vs.consts) != link(k) {
                        depends |= numbered.lane_inputs.get(usize::from(l) * 4 + usize::from(c)).copied().unwrap_or(0);
                    }
                }
            }
            if depends & !vs.output_inputs != 0 {
                return Err(MaliError::AttributeNumbering);
            }
            counted
        };
        // SAFETY: the numbering walk was made after `mark` and is gone; `vs` was
        // made before it, and nothing since allocated for `vs` (its link
        // constants are inline).
        unsafe { scratch.reset_to(mark) };
        vs.counted = counted;
    }
    Ok(vs)
}

/// Where Mesa's link resolves each lane of the IR operation `id` of `width`
/// lanes, `out` its lanes as the walk made them (`nir_scalar_resolved`,
/// nir_opt_varyings.c `deduplicate_outputs` and
/// `propagate_uniform_expressions`): 0 for a lane that is a scalar of its
/// own, or 1 + 4 * `id` + lane for a component of a vector operation, which
/// the link neither folds nor looks through. The link's NIR is vectors
/// (`nir_lower_alu_width` runs in the back end, after it), so:
///
/// * an operation of one lane is its own scalar;
/// * one whose lanes are all constants is folded (`nir_opt_constant_folding`);
/// * `a * 1.0` and `a + 0.0`, the constant the same in every lane, are `a`
///   (nir_opt_algebraic matches a vector constant lane by lane): the lanes
///   are `a`'s (`of`; varymerge_equal's `u * vec3(1.0)`, gm2_arithconst_3's
///   `diffuse * Albedo.rgb` of ones: merged);
/// * any other is kept: each lane a component of it, a constant lane too
///   (gm2_arithconst_4's `diffuse * vec3(0.0, 0.0, 1.0)`: both zeroes
///   stored; deqp_varylink_draw_single).
pub(super) fn vec_origins(
    w: &Walk<'_>,
    id: u32,
    a: AluOp,
    s: &[ir::Src; 3],
    width: usize,
    out: &[Val; 4],
    of: impl Fn(ir::Src, usize) -> u16,
) -> [u16; 4] {
    let width = width.min(4);
    let lanes = &out[..width];
    if lanes.iter().filter(|v| **v != Val::Undef).count() <= 1 || lanes.iter().all(|v| matches!(v, Val::Const(_))) {
        return [0; 4];
    }
    let unit = match a {
        AluOp::Fmul => Some(F32_ONE),
        AluOp::Fadd => Some(F32_ZERO),
        _ => None,
    };
    let mut made = [0u16; 4];
    if let Some(k) = unit.and_then(|u| (0..2).find(|&k| (0..width).all(|i| lane(w, s[k], i) == Val::Const(u)))) {
        for (i, t) in made.iter_mut().enumerate().take(width) {
            *t = of(s[1 - k], i);
        }
        return made;
    }
    for (i, t) in made.iter_mut().enumerate().take(width) {
        *t = (1 + 4 * id as usize + i).min(u16::MAX as usize) as u16;
    }
    made
}
