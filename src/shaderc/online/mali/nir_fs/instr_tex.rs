// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The texture look-up and size-query arms of [`walk_instr`], and the cube
//! direction they measure.

use super::*;

/// The arms of [`walk_instr`] for texture look-ups and size queries, in
/// their order: `None` when none takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_tex(
    f: &mut Fs<'_>,
    m: &Module<'_>,
    id: ir::InstrId,
    op: &ir::Op,
    vals: &mut [[Val; 4]],
    locals: &mut [[Val; 4]; MAX_LOCALS],
    prec: FsPrecision,
    top: bool,
    lp: Option<Unroll<'_>>,
) -> Result<Option<[Val; 4]>, MaliError> {
    let at = id.0 as usize;
    let mut out = [Val::Undef; 4];
    match *op {
        ir::Op::Tex {
            dim: ir::TexDim::Cube,
            shadow: false,
            proj: false,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod: ir::TexLod::Lod(level),
            offset: None,
        } => {
            let dir = [lane(vals, coord, 0), lane(vals, coord, 1), lane(vals, coord, 2)];
            let level = lane(vals, level, 0);
            if dir.contains(&Val::Undef) || level == Val::Undef || dir.iter().all(|v| matches!(v, Val::Const(_))) {
                return Err(MaliError::TexCoord);
            }
            /* `nir_scalar_is_zero`: the bits 0 */
            let explicit = level != Val::Const(0);
            let src = if prec.highp {
                for v in dir.into_iter().chain([level]) {
                    f.mark_mixed(v);
                }
                let first = f.nir.n;
                let (s, t) = f.nir.cube_desc(dir[0], dir[1], dir[2])?;
                let l = if explicit { f.nir.sfixed_8_8(level)? } else { Val::Undef };
                for id in first..f.nir.n {
                    f.origin[id] = at as u16;
                }
                [s, t, l]
            } else if explicit {
                /* a mediump level (its 8.8 word from an fp16 value):
                 * no reference */
                return Err(MaliError::TexKind);
            } else {
                dir
            };
            /* a highp sampler's look-up stays 32-bit in a highp
             * shader (case114_f.expect.json's `TEX_SINGLE ... .32`) */
            let bits = if prec.highp && prec.highp_samplers >> (sampler & 31) & 1 != 0 { 32 } else { 16 };
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src, bits, width: 1 })?;
            f.origin[n as usize] = at as u16;
            let cube = Some(Cube { lod: if explicit { CubeLod::Explicit } else { CubeLod::Zero } });
            f.push_look_up(TexLookup::new(sampler, TexCoord::Computed, cube, false, at, n))?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* `textureCube(s, dir, bias)` in a mediump shader (case 101
         * cubebias, varyconst_101_cubebias.expect.json): the look-up at
         * `COMPUTED_BIAS`, its third staging word `build_lod_bias_clamp`'s
         * `pack_32_2x16(sfixed_8_8(bias), 0)` of the mediump uniform
         * widened (pan_nir_lower_tex.c:144-149, :938-940: `F16_TO_F32
         * r2, u2.w0.h0` then the 8.8 chain, [`select`]); the direction's
         * lanes as a cube's at level 0, raw varying lanes and the
         * link's constant among them, of the shapes the implicit arm
         * takes ([`cube_dir_measured`]; fstex_cubebias_uni). The bias
         * is any of [`bias_taken`]'s forms; a highp shader's look-up has
         * no reference */
        ir::Op::Tex {
            dim: ir::TexDim::Cube,
            shadow: false,
            proj: false,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod: ir::TexLod::Bias(bias),
            offset: None,
        } if !prec.highp => {
            let dir = [lane(vals, coord, 0), lane(vals, coord, 1), lane(vals, coord, 2)];
            /* a uniform's lane, or a varying's lane read raw at fp32 as
             * the direction's (deqp_texlook_tf_cube_bias: `v_lodBias`
             * packed after `v_texCoord` in one `.v4` load, `FMA.f32
             * .clamp_m1_1 r0, r0^, ..` of its word, [`bias_lane`]), or a
             * computed or constant bias ([`bias_taken`]); one that folds to
             * zero is the implicit level's look-up */
            let bias = bias_taken(f, lane(vals, bias, 0))?;
            if !cube_dir_measured(f, m, coord, dir, bias == Val::Undef) {
                return Err(MaliError::TexCoord);
            }
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src: dir, bits: 16, width: 1 })?;
            f.origin[n as usize] = at as u16;
            let mut t =
                TexLookup::new(sampler, TexCoord::Computed, Some(Cube { lod: CubeLod::Computed }), false, at, n);
            t.bias = bias;
            f.push_look_up(t)?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* `textureCube(s, dir)` in a mediump shader (dEQP-GLES2's
         * texture cube cases, fstex_cube.expect.json): the look-up at
         * `COMPUTED_LOD` (pan_nir_lower_tex.c:944-945), two staging
         * words, `build_cube_desc`'s of the direction's lanes as case
         * 41's arm takes them ([`select`]), for the direction shapes
         * measured against Mesa ([`cube_dir_measured`]). Any other
         * direction, or a highp shader's look-up: no reference */
        ir::Op::Tex {
            dim: ir::TexDim::Cube,
            shadow: false,
            proj: false,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod: ir::TexLod::Implicit,
            offset: None,
        } if !prec.highp => {
            let dir = [lane(vals, coord, 0), lane(vals, coord, 1), lane(vals, coord, 2)];
            if !cube_dir_measured(f, m, coord, dir, true) {
                return Err(MaliError::TexCoord);
            }
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src: dir, bits: 16, width: 1 })?;
            f.origin[n as usize] = at as u16;
            let cube = Some(Cube { lod: CubeLod::Computed });
            f.push_look_up(TexLookup::new(sampler, TexCoord::Computed, cube, false, at, n))?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* `texelFetch(s, ivec2, 0)` of a highp shader: Mesa's `txf`,
         * `TEX_FETCH` on the coordinate's two integer words with no
         * level word (fbload_fbload.expect.json, of a `sampler2D`;
         * fbload_fbload_int.expect.json, of a `usampler2D`;
         * fbload_isamp.expect.json, of an `isampler2D`: the same
         * `.32.2d` word). A level other than the constant 0 has no
         * reference */
        ir::Op::Tex {
            dim: ir::TexDim::D2,
            shadow: false,
            proj: false,
            ret: ret @ (ir::ScalarType::F32 | ir::ScalarType::U32 | ir::ScalarType::I32),
            sampler,
            coord,
            lod: ir::TexLod::Fetch(level),
            offset: None,
        } if prec.highp => {
            if lane(vals, level, 0) != Val::Const(0) {
                return Err(MaliError::TexKind);
            }
            let (s, t) = (lane(vals, coord, 0), lane(vals, coord, 1));
            if s == Val::Undef || t == Val::Undef {
                return Err(MaliError::TexCoord);
            }
            let highp = prec.highp_samplers >> (sampler & 31) & 1 != 0;
            let bits = if highp || ret != ir::ScalarType::F32 { 32 } else { 16 };
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src: [s, t, Val::Undef], bits, width: 1 })?;
            f.origin[n as usize] = at as u16;
            f.push_look_up(TexLookup::new(sampler, TexCoord::Computed, None, true, at, n))?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* a 2D array's look-up of a mediump shader (case 42 es3array,
         * texmore_206_array; docs/notes/mali-texture-lookups.md 3):
         * `texture(s, vec3(uv, layer))` is `TEX_SINGLE .2d.array_enable
         * .computed` of the three lanes at fp32 (`F16_TO_F32` each, the
         * layer not rounded: the sampler clamps it), `texelFetch(s,
         * ivec3, 0)` `TEX_FETCH .2d.array_enable` of the three 32-bit
         * integers (pan_nir_lower_tex.c:835-849). A level other than the
         * constant 0, a constant lane: no reference */
        ir::Op::Tex {
            dim: ir::TexDim::D2Array,
            shadow: false,
            proj: false,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod,
            offset: None,
        } if !prec.highp => {
            let fetch = match lod {
                ir::TexLod::Implicit => false,
                ir::TexLod::Fetch(level) if lane(vals, level, 0) == Val::Const(0) => true,
                _ => return Err(MaliError::TexKind),
            };
            let mut src = [Val::Undef; 3];
            for (c, s) in src.iter_mut().enumerate() {
                let v = lane(vals, coord, c);
                let Val::Lane(n, _) = v else { return Err(MaliError::TexCoord) };
                let bits = f.nir.nodes[n as usize].bits;
                *s = match (fetch, bits) {
                    (true, 32) if !f.is_f16(v) => v,
                    (false, 16) => f.widen_any(v, at)?,
                    _ => return Err(MaliError::TexCoord),
                };
            }
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src, bits: 16, width: 1 })?;
            f.origin[n as usize] = at as u16;
            let mut t = TexLookup::new(sampler, TexCoord::Computed, None, fetch, at, n);
            t.array = true;
            f.push_look_up(t)?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* `texture`, `textureLod(.., 0.0)` and `texelFetch(.., 0)` of
         * a `sampler3D` in a highp shader (case 48 es3vol, case 206;
         * texmore_48, docs/notes/mali-texture-lookups.md 3): `TEX_SINGLE
         * .3d` of the three fp32 lanes at the computed level or at
         * `zero`, `TEX_FETCH .3d` of the three integers; the texels
         * 32-bit for a highp sampler. Another level, a bias, an
         * integer sampler: no reference */
        ir::Op::Tex {
            dim: ir::TexDim::D3,
            shadow: false,
            proj: false,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod,
            offset: None,
        } if prec.highp => {
            let (fetch, zero) = match lod {
                ir::TexLod::Implicit => (false, false),
                ir::TexLod::Lod(level) if lane(vals, level, 0) == Val::Const(0) => (false, true),
                ir::TexLod::Fetch(level) if lane(vals, level, 0) == Val::Const(0) => (true, false),
                _ => return Err(MaliError::TexKind),
            };
            let mut src = [Val::Undef; 3];
            for (c, s) in src.iter_mut().enumerate() {
                let v = lane(vals, coord, c);
                if v == Val::Undef {
                    return Err(MaliError::TexCoord);
                }
                f.mark_mixed(v);
                *s = v;
            }
            let bits = if prec.highp_samplers >> (sampler & 31) & 1 != 0 { 32 } else { 16 };
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src, bits, width: 1 })?;
            f.origin[n as usize] = at as u16;
            let mut t = TexLookup::new(sampler, TexCoord::Computed, None, fetch, at, n);
            t.d3 = true;
            t.zero = zero;
            f.push_look_up(t)?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* `textureSize` at level 0 of a 2D texture, a 2D array or a 3D
         * texture ([`Fs::tex_size`]; case 42, texmore_46, texmore_48).
         * `lower_txs_lod` makes another level's size a shift of this
         * one (pan_compiler.c:120), which no reference draws */
        ir::Op::TexSize { sampler, dim, lod } => {
            if lane(vals, lod, 0) != Val::Const(0) {
                return Err(MaliError::TexKind);
            }
            f.tex_size(sampler, dim, at, &mut out)?;
        }
        /* `texture(sampler2DShadow, vec3(uv, ref))` of a mediump shader
         * (case 218 shadowcmp, fsarith_218_shadowcmp.expect.json;
         * docs/notes/mali-fragcoord-fp16-ops.md): `TEX_SINGLE ... .16.r
         * .2d.shadow.computed` of three staging words, the fp16
         * coordinate's two lanes widened (`F16_TO_F32` each, as a
         * computed coordinate's, [`tex_highp`]) and the reference, an
         * fp32 constant pushed (`MOV.i32 r6, u5.w1`); the one texel
         * fp16 (a mediump sampler's). A computed reference, a highp
         * shader's look-up, a cube or an array shadow sampler: no
         * reference */
        ir::Op::Tex {
            dim: ir::TexDim::D2,
            shadow: true,
            proj: false,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod: ir::TexLod::Implicit,
            offset: None,
        } if !prec.highp => {
            let (s, t, r) = (lane(vals, coord, 0), lane(vals, coord, 1), lane(vals, coord, 2));
            if !f.is_f16(s) || !f.is_f16(t) {
                return Err(MaliError::TexCoord);
            }
            if !matches!(r, Val::Const(_)) {
                return Err(MaliError::TexKind);
            }
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src: [s, t, r], bits: 16, width: 1 })?;
            f.origin[n as usize] = at as u16;
            let mut l = TexLookup::new(sampler, TexCoord::Computed, None, false, at, n);
            l.shadow = true;
            f.push_look_up(l)?;
            out[0] = Val::Lane(n, 0);
        }
        /* `texture2DProj(s, v)` and `texture2DProj(s, v, bias)` of a
         * mediump shader, s, t and the divisor a varying's lanes nothing
         * else reads (deqp_texlook_tf_proj_vec3, _vec4_bias). A texture
         * argument stays as it is (`visit_enter(ir_texture *)`,
         * lower_precision.cpp:785-790), so the divide is fp32 on the
         * load's words: `FRCP.f32` of the divisor, `FMA.f32` of s and t by
         * it, the look-up at `COMPUTED` or `COMPUTED_BIAS` ([`select`]).
         * A computed coordinate's lanes are each in their own form, fp16
         * trees widened at the look-up and constants folded into the
         * divide (proj.rs, [`proj_lanes`]; deqp_texproj_*) */
        ir::Op::Tex {
            dim: ir::TexDim::D2,
            shadow: false,
            proj: true,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod: lod @ (ir::TexLod::Implicit | ir::TexLod::Bias(_)),
            offset: None,
        } if !prec.highp => {
            let src = [lane(vals, coord, 0), lane(vals, coord, 1), lane(vals, coord, 3)];
            /* a lane computed, a constant or a uniform's is the selection's
             * to take ([`proj_lanes`]) */
            if !src.iter().all(|&v| proj_lane_taken(f, v)) {
                return Err(MaliError::TexCoord);
            }
            let bias = match lod {
                ir::TexLod::Bias(b) => bias_taken(f, lane(vals, b, 0))?,
                _ => Val::Undef,
            };
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src, bits: 16, width: 1 })?;
            f.origin[n as usize] = at as u16;
            let mut t = TexLookup::new(sampler, TexCoord::Computed, None, false, at, n);
            t.proj = true;
            t.bias = bias;
            f.push_look_up(t)?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* `texture2D(s, uv, bias)` of a mediump shader at a whole vec2
         * varying (deqp_texlook_tf_2d_bias, _mip_bias_ll): the look-up at
         * `COMPUTED_BIAS`, the coordinate's two fp32 words and the bias's
         * 8.8 word as a cube's bias is built (pan_nir_lower_tex.c:938-940,
         * [`select`]); the bias a uniform's lane, widened, or a varying's
         * lane read raw ([`bias_lane`]), or another of [`bias_taken`]'s
         * forms. Any other coordinate is the look-up's two computed lanes
         * ([`computed_2d`]; `shaders.random.texture.fragment`'s forms,
         * deqp_tex2dc_*). A highp shader's: no reference */
        ir::Op::Tex {
            dim: ir::TexDim::D2,
            shadow: false,
            proj: false,
            ret: ir::ScalarType::F32,
            sampler,
            coord,
            lod: ir::TexLod::Bias(bias),
            offset: None,
        } if !prec.highp => {
            let (s, t) = (lane(vals, coord, 0), lane(vals, coord, 1));
            let bias = lane(vals, bias, 0);
            /* `texture2DProj(s, v, bias)`, which the front end writes as
             * the divide and this look-up (builtin_call.rs): the
             * projection's look-up ([`TexLookup::proj`]) of the divide's
             * raw lanes, whose nodes no one else reads */
            if let Some(src) = proj_divide(f, s, t) {
                let bias = bias_taken(f, bias)?;
                let n = f.nir.push_node(NirNode { kind: Kind::Tex, src, bits: 16, width: 1 })?;
                f.origin[n as usize] = at as u16;
                let mut t = TexLookup::new(sampler, TexCoord::Computed, None, false, at, n);
                t.proj = true;
                t.bias = bias;
                f.push_look_up(t)?;
                for (c, o) in out.iter_mut().enumerate() {
                    *o = Val::Lane(n, c as u8);
                }
            } else if let Some(coord) = computed_2d(f, m, s, t) {
                /* any other coordinate ([`computed_2d`]): the look-up's
                 * node holds its two lanes, which the selection stages as
                 * fp32 words ([`coord_2d_raw`]) or as a widened fp16 pair */
                let bias = bias_taken(f, bias)?;
                /* two constants with a bias that folds to zero: the plain
                 * look-up's constant coordinate */
                let (coord, src) = match (s, t) {
                    (Val::Const(x), Val::Const(y)) if bias == Val::Undef => (TexCoord::Const(x, y), [Val::Undef; 3]),
                    _ => (coord, [s, t, Val::Undef]),
                };
                let n = f.nir.push_node(NirNode { kind: Kind::Tex, src, bits: 16, width: 1 })?;
                f.origin[n as usize] = at as u16;
                let mut t = TexLookup::new(sampler, coord, None, false, at, n);
                t.bias = bias;
                f.push_look_up(t)?;
                for (c, o) in out.iter_mut().enumerate() {
                    *o = Val::Lane(n, c as u8);
                }
            } else {
                let v = match (f.input_lane(s), f.input_lane(t)) {
                    (Some((v, 0)), Some((w, 1))) if v == w && (v as usize) < MAX_VARYINGS => v,
                    _ => return Err(MaliError::TexCoord),
                };
                let bias = bias_taken(f, bias)?;
                let n = f.nir.push_node(NirNode { kind: Kind::Tex, src: [Val::Undef; 3], bits: 16, width: 1 })?;
                f.origin[n as usize] = at as u16;
                let mut t = TexLookup::new(sampler, TexCoord::Varying(v), None, false, at, n);
                t.bias = bias;
                f.push_look_up(t)?;
                for (c, o) in out.iter_mut().enumerate() {
                    *o = Val::Lane(n, c as u8);
                }
            }
        }
        ir::Op::Tex { sampler, coord, .. } => {
            if !matches!(op.es100_tex(), Some((Es100Tex::Tex2D, None))) {
                return Err(MaliError::TexKind);
            }
            let (s, t) = (lane(vals, coord, 0), lane(vals, coord, 1));
            let coord = match (f.input_lane(s), f.input_lane(t), s, t) {
                (Some((v, 0)), Some((w, 1)), ..) if v == w && v != POINT_COORD => {
                    /* a vec2 varying read whole (the references' coordinate),
                     * or the first two lanes of a wider one in a highp
                     * shader (gm2_texcoord_4's `v.xy` of a vec4, the
                     * load `.v4` when `.zw` is read too, `.v2` when not:
                     * docs/notes/mali-tex-coords.md). A mediump shader's
                     * has no reference here */
                    let comps = m.inputs.iter().find(|d| d.slot() == IoSlot::Varying(v)).map(|d| d.components);
                    if comps < Some(2) || (comps != Some(2) && !prec.highp) {
                        return Err(MaliError::TexCoord);
                    }
                    TexCoord::Varying(v)
                }
                (None, None, Val::Const(x), Val::Const(y)) => TexCoord::Const(x, y),
                /* a computed coordinate: fp32 values of a highp shader,
                 * fp16 ones of a mediump shader, which the look-up reads
                 * converted (`F16_TO_F32`, [`select`]) */
                _ if s != Val::Undef && t != Val::Undef => TexCoord::Computed,
                _ => return Err(MaliError::TexCoord),
            };
            let src = match coord {
                TexCoord::Computed => [s, t, Val::Undef],
                _ => [Val::Undef; 3],
            };
            /* a highp sampler's look-up is 32-bit in a highp shader, as
             * a cube's (fbload_mipgen.expect.json's `TEX_SINGLE ... .32
             * .2d.computed` of `highp sampler2D u_src`) */
            let bits = if prec.highp && prec.highp_samplers >> (sampler & 31) & 1 != 0 { 32 } else { 16 };
            let n = f.nir.push_node(NirNode { kind: Kind::Tex, src, bits, width: 1 })?;
            f.origin[n as usize] = at as u16;
            f.push_look_up(TexLookup::new(sampler, coord, None, false, at, n))?;
            for (c, o) in out.iter_mut().enumerate() {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* a `discard` outside `if (c) discard;`: `demote`, which
         * `bi_emit_intrinsic` makes `DISCARD.f32 0, 0 .eq`
         * (bifrost_compile.c:1974-1977). As a statement of `main`
         * itself (deqp_ctrlflow_disc_basic_always, after the colour's
         * store); one in a block under a run-time `if` or in a kept
         * loop has no reference */
        _ => return Ok(None),
    }
    Ok(Some(out))
}

/// The direction of a mediump `textureCube` at the implicit level or with
/// a bias is one of the shapes measured byte-equal to Mesa 26.2.1's
/// drm-shim (fstex_cube*):
///
/// - raw: each lane a varying's lane or a constant fp16 holds exactly,
///   one varying lane at least, each varying read whole unless it is the
///   coordinate itself (fstex_cube, fstex_cubedir_twovary, _constneg,
///   _rawhalf, _v4part). The cube ops read the load's fp32 words
///   (`src_f32`) and the constant as an operand: +-1.0 the table's
///   `0x3F800000`, 0.5 an FAU word (their sources have no swizzle,
///   valhall.c CUBEFACE1).
/// - pair: x and y fp16 trees of `+`, `*` and negation over varying
///   lanes, constants and uniforms, vectorised as one pair (the colour's
///   forms, [`ADMITTED`], checked in [`select`]); z a constant or a
///   uniform (fstex_cubeface4, fstex_cubedir_face4uni, _uniscale, _fmak,
///   _pairhalf). Each lane is `F16_TO_F32`'d at the look-up, a constant z
///   rounded to fp16 first ([`cube_lane`]).
///
/// - arith: x and y fp16 trees, z one too, an fp32 sum or product of two
///   raw varying lanes, a constant or a uniform's lane: x and y one pair,
///   z alone (deqp_texlook_rnd_cube92, _cube117, deqp_texcube_arith_*).
/// - wide: fp32 sums and products of raw lanes, constants and
///   `float(int(v))` ([`cube_wide_lane`]; deqp_texcube_arith_allf11).
///
/// Measured otherwise, and so refused:
/// - a raw constant fp16 does not hold (`vec3(a2, 0.1)`,
///   fstex_cubeno_texcoord_rawtenth): Mesa rounds it to fp16 and reads the
///   widened value from an FAU word; the raw lanes here keep the fp32
///   constant;
/// - raw lanes beside a uniform (`vec3(a2, u)`): Mesa keeps the varying
///   fp32, the pair path narrows it;
/// - gl_FragCoord or gl_PointCoord: Mesa keeps them fp32;
/// - a product with 2.0 left alone (`a2 * 2.0`): Mesa's late rule makes it
///   `FADD.v2f16 r0, r0^, r0^` (bifrost_nir_algebraic.py:31), which the
///   pair here does not. Under an add it is the fused `FMA` (dEQP's
///   `v.x*2.0 - 1.0`), measured equal.
pub(super) fn cube_dir_measured(f: &Fs<'_>, m: &Module<'_>, coord: ir::Src, dir: [Val; 3], implicit: bool) -> bool {
    /* a varying's lane; gl_PointCoord's ([`POINT_COORD`]) is none */
    let varying = |v: Val| f.input_lane(v).is_some_and(|(loc, _)| (loc as usize) < MAX_VARYINGS);
    /* ours loads the lanes read. Mesa's load of a direction built of
     * parts is the varying's whole width in the forms measured so
     * (fstex_cubeno_texcoord_partialx: `a2.x` loads `.v2`), and the lanes
     * read in others (a vec4's `.x, .y, .z` loads `.v3`); no rule found
     * gives the width for every form (docs/notes/mali-cube-textures.md
     * (h), "The raw load's width"). So the raw lanes must read every
     * component of each float vector varying, where both loads are its
     * width. A varying that is the coordinate itself (`a4.xyz`) is a
     * texture argument, which lower_precision leaves as it is
     * (`visit_enter(ir_texture *)`, lower_precision.cpp:785-790): the
     * lanes read (fstex_cubedir_v4part) */
    let direct = matches!(m.def(coord.val), Some(ir::Op::LoadInput { .. }));
    let whole = |loc: u8| {
        let lanes = dir.iter().filter_map(|&v| f.input_lane(v)).filter(|&(l, _)| l == loc);
        let read = lanes.fold(0u8, |r, (_, c)| r | 1 << c);
        m.inputs.iter().any(|d| {
            d.kind == IoKind::Varying
                && d.location == loc
                && is_float_varying(d.gl_type)
                && !is_matrix(d.gl_type)
                && u32::from(read) + 1 == 1 << d.components
        })
    };
    let uniform = |v: Val| f.alu_of(v).is_none() && f.uniform_dword(v).is_some();
    /* `whole` of the varying lanes a scalar-lane direction reads, its
     * `float(int(v))` lanes' among them ([`cube_scalar_lane`]) */
    let whole_read = |loc: u8| {
        let read = dir.iter().fold(0u8, |r, &v| match cube_scalar_lane(f, v) {
            Some(ScalarLane::Input(l, c) | ScalarLane::Trunc(l, c)) if l == loc => r | 1 << c,
            _ => r,
        });
        m.inputs.iter().any(|d| {
            d.kind == IoKind::Varying
                && d.location == loc
                && is_float_varying(d.gl_type)
                && !is_matrix(d.gl_type)
                && u32::from(read) + 1 == 1 << d.components
        })
    };
    /* an fp16 tree; `fused`: an fadd takes it into its FMA (the fadd's
     * one product; with two, which one fuses is not measured) */
    fn tree(f: &Fs<'_>, v: Val, fused: bool, leaf: &dyn Fn(Val) -> bool) -> bool {
        let Some((op, s)) = f.alu_of(v) else { return leaf(v) };
        let fmul = |v: Val| matches!(f.alu_of(v), Some((Alu::Fmul, _)));
        match op {
            Alu::Fneg => tree(f, s[0], false, leaf),
            Alu::Fadd => {
                let one = fmul(s[0]) != fmul(s[1]);
                tree(f, s[0], one, leaf) && tree(f, s[1], one, leaf)
            }
            Alu::Fmul if !fused && (s[0] == Val::Const(F32_TWO) || s[1] == Val::Const(F32_TWO)) => false,
            Alu::Fmul => tree(f, s[0], false, leaf) && tree(f, s[1], false, leaf),
            _ => false,
        }
    }
    let exact = |v: Val| matches!(v, Val::Const(c) if f16_exact(c).is_some());
    let raw = dir.iter().all(|&v| varying(v) || exact(v))
        && dir.iter().any(|&v| varying(v))
        && (direct || dir.iter().filter_map(|&v| f.input_lane(v)).all(|(loc, _)| whole(loc)));
    let leaf = |v: Val| varying(v) || uniform(v) || matches!(v, Val::Const(_));
    let pair = dir[..2].iter().all(|&v| f.alu_of(v).is_some() && tree(f, v, false, &leaf))
        && (matches!(dir[2], Val::Const(_)) || uniform(dir[2]));
    /* the difference of two vec3 varyings ([`cube_difference`]), at the
     * implicit level */
    let difference = implicit && (cube_difference(f, m, dir) || cube_uniform_difference(f, m, coord, dir));
    /* dEQP's cube faces ([`cube_face`]) */
    let face = cube_face(f, dir).is_some();
    /* three constants. Mesa folds nothing of the cube rows; they take the
     * constants as operands, inline or a pushed word
     * (deqp_fmaloc_tc_cube_const's `CUBEFACE1 r0, 0x0, 0x0, 0x0`,
     * deqp_texcoord_rnd_swizzle_const's `CUBEFACE1 r0, u2.w0, 0x3F800000,
     * 0x3F800000` of -3.0, deqp_texcoord_rnd_add_const's `IADD_IMM.i32`
     * constant; plan #387 mali-train-5c, step TC-TC2), at either level
     * (deqp_tc5_rnd_20's bias `float(b)`: the bias's load after the cube
     * rows). A uniform's lane among them has no reference (Mesa would
     * widen its fp16 half) */
    let words = dir.iter().all(|&v| matches!(v, Val::Const(_)));
    /* lanes that are each a value of its own at fp32 ([`cube_scalar_lane`]:
     * an int uniform's float, `float(int(v))` of a varying's lane, a
     * mediump uniform's lane widened, beside raw varying lanes and
     * constants), at either level; the varyings read raw as `raw`'s */
    let lanes = dir.map(|v| cube_scalar_lane(f, v));
    let ntree = dir
        .iter()
        .filter(|&&v| cube_scalar_lane(f, v).is_none() && f.alu_of(v).is_some() && tree(f, v, false, &leaf))
        .count();
    let scalar = (lanes.iter().filter(|l| l.is_some()).count() + ntree == 3 && ntree <= 1)
        && (ntree == 1
            || lanes
                .iter()
                .any(|l| matches!(l, Some(ScalarLane::Int(_) | ScalarLane::Trunc(..) | ScalarLane::Uniform(_)))))
        && (direct
            || lanes.iter().flatten().all(|l| match *l {
                ScalarLane::Input(loc, _) | ScalarLane::Trunc(loc, _) => whole_read(loc),
                _ => true,
            }));
    /* fp32 sums and products of raw lanes beside such lanes
     * ([`cube_wide_lane`]; an int uniform's float as a leaf too, which
     * the selection refuses) */
    let wide = dir.iter().any(|&v| cube_wide_lane(f, v, true))
        && dir.iter().all(|&v| {
            cube_wide_lane(f, v, true)
                || matches!(
                    cube_scalar_lane(f, v),
                    Some(ScalarLane::Const | ScalarLane::Input(..) | ScalarLane::Trunc(..) | ScalarLane::Int(_))
                )
        });
    /* fp16 vector arithmetic: x and y fp16 trees, z one too, an fp32
     * operation of two raw lanes ([`bias_pair`]'s form), a constant or a
     * uniform's lane. Mesa vectorises x and y as one pair and z alone, each
     * widened at the look-up (`f2f32`), z on the loads' words where its
     * operands are both conversions of them (deqp_texlook_rnd_cube92,
     * _cube117, deqp_texcube_arith_51, _111, _129, deqp_tc5_rnd_126,
     * deqp_texcoord_rnd_bias_const; the selection's `CubeDir::PairWide`) */
    let fp16 = |v: Val| matches!(v, Val::Lane(n, _) if f.nir.nodes[n as usize].bits == 16);
    let arith = dir[..2].iter().all(|&v| f.alu_of(v).is_some() && fp16(v) && tree(f, v, false, &leaf))
        && ((f.alu_of(dir[2]).is_some() && fp16(dir[2]) && tree(f, dir[2], false, &leaf))
            || bias_pair(f, dir[2]).is_some()
            || matches!(dir[2], Val::Const(_))
            || uniform(dir[2]));
    raw || pair || words || face || difference || scalar || wide || arith
}

/// A mediump cube direction that is `a - b` of two `vec3` varyings, the
/// shader's only two, lane for lane (deqp_fmaloc_tc_cube_rnd_sub,
/// `shaders.random.texture.fragment`'s `textureCube(a, c - b)`). Mesa
/// 26.2.1 narrows the two loads' lanes as pairs, re-pairs `b`'s x and y
/// across the loads (`MKVEC.v2i16 r3, r1.h1, r2.h0`), subtracts x and y as
/// one pair (`FADD.v2f16 r0, r0^, r3^.neg`) and z alone (`FADD.v2f16 r1,
/// r1^.h00, r2^.neg.h11`), then widens each lane: [`vectorise`]'s pair and
/// [`lane_tree`]'s lane, byte-equal (plan #387 mali-train-5c, step TC-TC4).
/// The re-paired lanes under the negation are a production no other
/// reference draws (`Mk` at `NegSrc`), admitted for this direction alone
/// ([`select`]). Sums, other widths and a third varying have no reference.
pub(super) fn cube_difference(f: &Fs<'_>, m: &Module<'_>, dir: [Val; 3]) -> bool {
    let vec3s = m.inputs.iter().filter(|d| d.kind == IoKind::Varying);
    vec3s.clone().count() == 2
        && vec3s.clone().all(|d| d.components == 3 && is_float_varying(d.gl_type))
        && cube_difference_lanes(f, dir)
}

/// The lanes of [`cube_difference`]: lane `i` is `a.i - b.i` of two
/// varyings `a` and `b`, the same two in the three lanes.
pub(super) fn cube_difference_lanes(f: &Fs<'_>, dir: [Val; 3]) -> bool {
    let lane = |i: usize| {
        let (Alu::Fadd, s) = f.alu_of(dir[i])? else { return None };
        let (Alu::Fneg, t) = f.alu_of(s[1])? else { return None };
        if f.alu_of(s[0]).is_some() || f.alu_of(t[0]).is_some() {
            return None;
        }
        let ((a, ca), (b, cb)) = (f.input_lane(s[0])?, f.input_lane(t[0])?);
        (ca as usize == i && cb as usize == i && a != b && (a.max(b) as usize) < MAX_VARYINGS).then_some((a, b))
    };
    match (lane(0), lane(1), lane(2)) {
        (Some(x), Some(y), Some(z)) => x == y && y == z,
        _ => false,
    }
}

/// A mediump cube direction that is `a - b` of a `vec3` varying, the
/// shader's only varying, and a mediump `vec3` uniform, lane for lane
/// (`shaders.random.texture.fragment.111`'s `textureCube(a, c - b)`,
/// deqp_texcoord2_cube_sub_uni). Mesa 26.2.1 narrows x and y of the load
/// as one pair and z alone, subtracts the uniform's x and y as one pair
/// (`FADD.v2f16 r0, r0^, u2.w0.neg`) and z alone (`FADD.v2f16 r1,
/// r1^.h00, u2.w1.neg.h00`), then widens each lane: the pair and the lane
/// of [`cube_difference`]. The direction is one vector operation of the
/// source, `fadd(c, fneg(b))` of the uniform read whole, not lanes of
/// several uniforms that stand next to each other.
pub(super) fn cube_uniform_difference(f: &Fs<'_>, m: &Module<'_>, coord: ir::Src, dir: [Val; 3]) -> bool {
    let mut vary = m.inputs.iter().filter(|d| d.kind == IoKind::Varying);
    let one = vary.next().is_some_and(|d| d.components == 3 && is_float_varying(d.gl_type)) && vary.next().is_none();
    let whole = |s: &ir::Src| s.swizzle[..3] == [0, 1, 2];
    let vector = match m.def(coord.val) {
        Some(ir::Op::Alu(ir::AluOp::Fadd, [a, n, _])) if whole(&coord) && whole(a) && whole(n) => match m.def(n.val) {
            Some(ir::Op::Alu(ir::AluOp::Fneg, [b, ..])) if whole(b) => {
                matches!(m.def(a.val), Some(ir::Op::LoadInput { .. }))
                    && matches!(m.def(b.val), Some(ir::Op::LoadUniform { comps: 3, .. }))
            }
            _ => false,
        },
        _ => false,
    };
    one && vector && cube_uniform_difference_lanes(f, dir)
}

/// The lanes of [`cube_uniform_difference`]: lane `i` is `a.i - b.i` of a
/// varying `a` and a uniform `b`, the same two in the three lanes.
pub(super) fn cube_uniform_difference_lanes(f: &Fs<'_>, dir: [Val; 3]) -> bool {
    let lane = |i: usize| {
        let (Alu::Fadd, s) = f.alu_of(dir[i])? else { return None };
        let (Alu::Fneg, t) = f.alu_of(s[1])? else { return None };
        let (a, ca) = f.input_lane(s[0])?;
        /* a uniform's lanes are one node of one lane per dword */
        let d = f.uniform_dword(t[0])?.checked_sub(i as u16)?;
        (ca as usize == i && matches!(t[0], Val::Lane(_, 0)) && (a as usize) < MAX_VARYINGS).then_some((a, d))
    };
    match (lane(0), lane(1), lane(2)) {
        (Some(x), Some(y), Some(z)) => x == y && y == z,
        _ => false,
    }
}

/// The coordinate of a mediump `texture2D(s, uv, bias)` that is not a
/// `vec2` varying read whole: [`TexCoord::Computed`], its two lanes the
/// look-up node's sources, as the look-up with no bias takes it
/// ([`instr_tex`]'s last arm; the selection knows the forms,
/// [`coord_2d_raw`] and the pair's trees, and refuses any other). None: a
/// `vec2` varying read whole, or a lane with no value.
pub(super) fn computed_2d(f: &Fs<'_>, m: &Module<'_>, s: Val, t: Val) -> Option<TexCoord> {
    if s == Val::Undef || t == Val::Undef {
        return None;
    }
    if let (Some((v, 0)), Some((w, 1))) = (f.input_lane(s), f.input_lane(t)) {
        let comps = m.inputs.iter().find(|d| d.slot() == IoSlot::Varying(v)).map(|d| d.components);
        if v == w && (v as usize) < MAX_VARYINGS && comps == Some(2) {
            return None;
        }
    }
    Some(TexCoord::Computed)
}

/// `(s, t)` of a projection the front end divided before a biased 2D
/// look-up: `s * rcp(q)` and `t * rcp(q)` of one reciprocal, s, t and q
/// raw varying lanes ([`bias_lane`]), or a constant s or t the walk's
/// rules folded ([`proj_divide_folded`]). Some([s, t, q]), the projection
/// look-up's sources ([`TexLookup::proj`]).
pub(super) fn proj_divide(f: &Fs<'_>, s: Val, t: Val) -> Option<[Val; 3]> {
    proj_divide_folded(f, s, t).or_else(|| {
        let (Alu::Fmul, a) = f.alu_of(s)? else { return None };
        let (Alu::Fmul, b) = f.alu_of(t)? else { return None };
        if a[1] != b[1] {
            return None;
        }
        let (Alu::Frcp, q) = f.alu_of(a[1])? else { return None };
        let src = [a[0], b[0], q[0]];
        src.iter().all(|&v| bias_lane(f, v).is_some()).then_some(src)
    })
}

/// A look-up's bias that is a float varying's lane, the varying read by
/// nothing else: Mesa keeps a texture argument as it is
/// (`visit_enter(ir_texture *)`, lower_precision.cpp:785-790), so the lane
/// is the load's fp32 word, the 8.8 chain's first source
/// (deqp_texlook_tf_cube_bias). Some((location, lane)).
pub(super) fn bias_lane(f: &Fs<'_>, v: Val) -> Option<(u8, u8)> {
    f.input_lane(v).filter(|&(loc, _)| (loc as usize) < MAX_VARYINGS)
}

/// The bias a mediump look-up keeps, as `va_lower_tex` lowers it
/// (`build_lod_bias_clamp`, pan_nir_lower_tex.c:144-149): `Val::Undef` for
/// a bias that folds to the constant zero, which Mesa's look-up drops (a
/// plain `.computed` with no bias word, deqp_texmiscres_tk_rnd_bias_zero);
/// any other constant, whose 8.8 word Mesa folds and pushes
/// (deqp_fmaloc_tk_rnd_bias: `MOV.i32 r2, u2.w0` of `0x400`, [`bias_word`]);
/// a uniform's lane or a raw varying lane ([`bias_lane`]); two raw varying
/// lanes in fp32 ([`bias_pair`]); or another computed lane, an fp16 tree
/// widened at the look-up (deqp_texmiscres_tk_rnd_cube_bias_const's `b +
/// 0.75`: `FADD.v2f16`, `F16_TO_F32`), whose forms the selection checks as
/// a cube direction's lane ([`cube_lane`]). Anything else: `TexKind`.
pub(super) fn bias_taken(f: &Fs<'_>, v: Val) -> Result<Val, MaliError> {
    /* `b - b`: NIR's inexact `fadd(a, fneg(a))` is 0.0
     * (nir_opt_algebraic.py), so Mesa's look-up has no bias word
     * (deqp_texlook_rnd_cube92's `b - b`: `.computed`) */
    let cancels = |a: Val, b: Val| matches!(f.alu_of(b), Some((Alu::Fneg, [x, ..])) if x == a);
    if let Some((Alu::Fadd, [a, b, _])) = f.alu_of(v) {
        if cancels(a, b) || cancels(b, a) {
            return Ok(Val::Undef);
        }
    }
    match v {
        Val::Const(0) => Ok(Val::Undef),
        Val::Const(_) => Ok(v),
        _ if f.uniform_dword(v).is_some() || bias_lane(f, v).is_some() || bias_pair(f, v).is_some() => Ok(v),
        _ if f.alu_of(v).is_some() => Ok(v),
        _ => Err(MaliError::TexKind),
    }
}

/// A bias that is a sum of two different raw varying lanes, or a product
/// of two, each a texture argument's mediump read: lower_precision makes it
/// `f2f32(op(f2fmp(a), f2fmp(b)))`, which the late rule "if an opcode is
/// surrounded by conversions, remove the conversions" makes fp32 on the
/// loads' words (nir_opt_algebraic.py:4176-4178; deqp_texmisc_tk_rnd
/// _cube_bias's `c + b`, `FADD.f32 r0, r1^, r0^`; deqp_texmiscres_fcm_rnd
/// _cube_bias_neg's `b * float(b)`, `FMA.f32 r2, r2^, r2^, 0x0.neg`). A sum
/// of one lane twice is no such pair: the early rule makes it `a * 2.0`,
/// whose constant is no conversion, so it stays fp16 (`FADD.v2f16 r2,
/// r2^.h00, r2^.h00` after the late `fmul(a, 2.0)` to `fadd(a, a)`,
/// deqp_texmiscres_tk_rnd_bias_sum_dead_cubes). Some((op, the two lanes)).
pub(super) fn bias_pair(f: &Fs<'_>, v: Val) -> Option<(Alu, [(u8, u8); 2])> {
    let (op @ (Alu::Fadd | Alu::Fmul), s) = f.alu_of(v)? else { return None };
    let raw = |v: Val| if f.alu_of(v).is_none() { bias_lane(f, v) } else { None };
    let (a, b) = (raw(s[0])?, raw(s[1])?);
    (op == Alu::Fmul || a != b).then_some((op, [a, b]))
}

/// A bias that is `exp2` of a raw pair ([`bias_pair`]), computed at fp32
/// on the loads' words as Mesa 26.2.1 computes it: `bi_lower_bit_size`
/// makes the fp16 `fexp2` fp32, `f2f32(f2fmp(a@32))` is `a`
/// (nir_opt_algebraic.py), and the pair's operation, surrounded by
/// conversions, is fp32 as [`bias_pair`]'s (deqp_fs99_bias,
/// dEQP-GLES2.functional.shaders.random.all_features.fragment.99's
/// `exp2(c.t + float(b))`: `FADD.f32 r2, r4^, r2^`, then `bi_fexp_32`'s
/// `FMA_RSCALE.f32`, `F32_TO_S32`, `FEXP.f32` and the 8.8 chain, with no
/// narrowing). Some((op, the two lanes)) of the pair.
pub(super) fn bias_exp2_pair(f: &Fs<'_>, v: Val) -> Option<(Alu, [(u8, u8); 2])> {
    let (Alu::Fexp2, [x, ..]) = f.alu_of(v)? else { return None };
    bias_pair(f, x)
}

/// The raw varying lanes a look-up's bias reads as the loads' fp32 words
/// ([`bias_lane`], [`bias_pair`], [`bias_exp2_pair`]), each once.
pub(super) fn bias_raw_lanes(f: &Fs<'_>, v: Val) -> [Option<(u8, u8)>; 2] {
    match (bias_lane(f, v), bias_pair(f, v).or_else(|| bias_exp2_pair(f, v))) {
        (Some(l), _) => [Some(l), None],
        (None, Some((_, [a, b]))) => [Some(a), (a != b).then_some(b)],
        _ => [None, None],
    }
}

/// A bias that is an fp16 tree, widened at the look-up ([`bias_taken`]):
/// computed, and neither a raw varying lane, a raw pair nor `exp2` of one
/// ([`bias_exp2_pair`]).
pub(super) fn bias_fp16(f: &Fs<'_>, v: Val) -> bool {
    f.alu_of(v).is_some() && bias_lane(f, v).is_none() && bias_pair(f, v).is_none() && bias_exp2_pair(f, v).is_none()
}

/// The two computed lanes of a cube face ([`cube_face`]) in the direction's
/// order: (the lane, its sum, negated).
type FaceLanes = [(usize, Val, bool); 2];

/// A mediump cube direction that is a face of dEQP's `TexCubeShader`
/// (es2fTextureSpecificationTests.cpp; `texture.specification.*_cube`):
/// one lane a constant fp16 holds exactly, the two others `c * k + j` of
/// two different lanes of one varying with the same constants `k` and
/// `j`, each as it is or negated (`vec3(-1, -y, +x)` of `x = v.x*2.0 -
/// 1.0`, `y = v.y*2.0 - 1.0`). Some((the constant's lane, the two other
/// lanes in the direction's order as (lane, its sum, negated))).
///
/// Mesa 26.2.1 pairs the two sums in the direction's order (`FMA.v2f16
/// r0, r0^.h10, ..` for `(-1, -y, +x)`, fstex_cubeface0, deqp_fmaloc_tc_cube
/// _face; `r0^` for `(+x, -1, -y)`, fstex_cubeface2). Both lanes negated
/// are one pair's negation (`FADD.v2f16 r0, r0^.neg, 0x0.neg`,
/// fstex_cubeface1, fstex_cubeface4), one lane negated the negation of
/// its half alone (`FADD.v2f16 r1, r0.neg.h00, 0x0.neg`, fstex_cubeface0;
/// `.h11`, fstex_cubeface2, fstex_cubeface5); each lane is `F16_TO_F32`'d
/// at the look-up and the constant is a cube row's operand (plan #387
/// mali-train-5c, step TC-TC1). The six faces are the forms measured; a
/// sum of another form beside a constant lane has no reference.
pub(super) fn cube_face(f: &Fs<'_>, dir: [Val; 3]) -> Option<(usize, FaceLanes)> {
    let k = dir.iter().position(|v| matches!(v, Val::Const(_)))?;
    let Val::Const(c) = dir[k] else { return None };
    f16_exact(c)?;
    let strip = |i: usize| match f.alu_of(dir[i]) {
        Some((Alu::Fneg, s)) => (i, s[0], true),
        _ => (i, dir[i], false),
    };
    let lanes = match k {
        0 => [strip(1), strip(2)],
        1 => [strip(0), strip(2)],
        _ => [strip(0), strip(1)],
    };
    /* `lane * k + j`: (the varying's location and lane, k, j) */
    let sum = |v: Val| {
        let (Alu::Fadd, s) = f.alu_of(v)? else { return None };
        let (prod, j) = match (s[0], s[1]) {
            (p, Val::Const(j)) | (Val::Const(j), p) => (p, j),
            _ => return None,
        };
        let (Alu::Fmul, t) = f.alu_of(prod)? else { return None };
        let (lane, k) = match (t[0], t[1]) {
            (l, Val::Const(k)) | (Val::Const(k), l) => (l, k),
            _ => return None,
        };
        let (loc, c) = f.input_lane(lane)?;
        ((loc as usize) < MAX_VARYINGS).then_some((loc, c, k, j))
    };
    let (a, b) = (sum(lanes[0].1)?, sum(lanes[1].1)?);
    (a.0 == b.0 && a.1 != b.1 && a.2 == b.2 && a.3 == b.3).then_some((k, lanes))
}

/// Mesa's descriptor index of sampler binding `b` (the texture and sampler
/// index `nir_lower_samplers` gives a look-up: its uniform's first index
/// plus the element's), `read` the bindings a live look-up or size query
/// reads. Mesa numbers the sampler uniforms that survive its link in
/// declaration order, and an array's elements together:
/// - a sampler or sampler array of its own is kept when an element is
///   read, the array cut after the last element read (`update_array_sizes`
///   of the GLSL link): `sa[1]` of `samplerCube sa[2]` read alone is index
///   1 (fstex_cubeno_texarrayelement_implicit: the handle `0x20011801`),
///   and a sampler declared before it and not read takes no index;
/// - a struct's sampler members are all kept, whole, when the struct is
///   (deqp_texcoord_uapi_unused_cube_elem: `u_var.m3[1]` is index 6, after
///   `m0`, `m1`, `m2[3]` and `m3[0]`, none of them read), and an array of
///   structs has each member's elements together
///   (deqp_texcoord_uapi_struct_in_array: `u_var[0].m1` is index 3, after
///   `m0` of the three elements).
///
/// Not seen from here: a struct of which only non-sampler members are read
/// (taken as removed), and an array of structs cut after its last element
/// read (taken whole).
pub(super) fn sampler_desc_index(m: &Module<'_>, b: u8, read: impl Fn(u8) -> bool) -> u8 {
    /* a row's name without its indices: the rows of one member of an
     * array of structs share it (`u[0].m1`, `u[1].m1`) */
    fn key(n: &str) -> impl Iterator<Item = u8> + '_ {
        let mut depth = 0u32;
        n.bytes().filter(move |&c| {
            depth += u32::from(c == b'[');
            let keep = depth == 0;
            depth -= u32::from(c == b']' && depth > 0);
            keep
        })
    }
    fn root(n: &str) -> impl Iterator<Item = u8> + '_ {
        key(n).take_while(|&c| c != b'.')
    }
    let sampler = |u: &&ir::UniformDecl<'_>| u.dword_off == crate::shaderc::SHC_UNIFORM_NO_BLOCK;
    let range = |u: &ir::UniformDecl<'_>| u32::from(u.binding)..u32::from(u.binding) + u32::from(u.array_len.max(1));
    let reads = |u: &ir::UniformDecl<'_>, from: u32| (from..range(u).end).any(|y| u8::try_from(y).is_ok_and(&read));
    let mut index = 0u8;
    for (i, u) in m.uniforms.iter().enumerate().filter(|(_, u)| sampler(u)) {
        if m.uniforms[..i].iter().filter(sampler).any(|p| key(p.name).eq(key(u.name))) {
            continue;
        }
        let member = u.name.contains('.');
        let kept = member
            && m.uniforms.iter().filter(sampler).any(|v| root(v.name).eq(root(u.name)) && reads(v, range(v).start));
        for v in m.uniforms.iter().filter(sampler).filter(|v| key(v.name).eq(key(u.name))) {
            for x in range(v) {
                if x == u32::from(b) {
                    return index;
                }
                index += u8::from(if member { kept } else { reads(v, x) });
            }
        }
    }
    index
}
