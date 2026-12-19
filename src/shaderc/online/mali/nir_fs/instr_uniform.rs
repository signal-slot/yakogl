// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The uniform load arms of [`walk_instr`].

use super::*;
use crate::gl::consts::{GL_UNSIGNED_INT, GL_UNSIGNED_INT_VEC2, GL_UNSIGNED_INT_VEC3, GL_UNSIGNED_INT_VEC4};

/// The arms of [`walk_instr`] for uniform loads, in their order: `None`
/// when none takes the instruction.
#[allow(unused_variables, unused_mut, clippy::too_many_arguments)]
pub(super) fn instr_uniform(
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
        ir::Op::LoadUniform { dword_off, comps } if prec.highp => {
            /* an int or bool uniform's words are raw bits, read as a
             * float's are (docs/notes/mali-int-uniforms.md) */
            let (base, size) = uniform_load(m, dword_off)?;
            let first = dword_off - base;
            if first + u16::from(comps) > size {
                return Err(MaliError::Defect(Defect::IrIndex));
            }
            let before = f.nir.n;
            let n = f.nir.load(Kind::Uniform { dword: base, comps: size as u8 })?;
            if f.nir.n > before {
                f.origin[n as usize] = at as u16;
            }
            for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                *o = Val::Lane(n, (first as usize + c) as u8);
            }
        }
        ir::Op::LoadUniform { dword_off, comps } => {
            let decl = m.uniforms.iter().find(|u| {
                u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                    && dword_off >= u.dword_off
                    && dword_off < u.dword_off + u.dwords.max(1)
            });
            /* an int or a bool: one 32-bit word (a bool's as GL stores
             * it, read as it is, intbig_case112.expect.json); an ivec's
             * lanes too (deqp_intval_reslib_mixed_fs's `ivec3 ref_out0`,
             * `ICMP_OR.u32.eq.m1 r1, r1^, u2.w1, 0x0`), and a uint's or a
             * uvec's (deqp_sweep226_negapi_uni's `U32_TO_F32 r4, u5.w0`) */
            let int = decl.is_some_and(|u| {
                matches!(
                    u.gl_type as u32,
                    GL_INT
                        | GL_INT_VEC2
                        | GL_INT_VEC3
                        | GL_INT_VEC4
                        | GL_BOOL
                        | GL_BOOL_VEC2
                        | GL_BOOL_VEC3
                        | GL_BOOL_VEC4
                        | GL_UNSIGNED_INT
                        | GL_UNSIGNED_INT_VEC2
                        | GL_UNSIGNED_INT_VEC3
                        | GL_UNSIGNED_INT_VEC4
                )
            });
            /* a float uniform Mesa keeps fp32 (`FsPrecision::fp32_uniforms`):
             * each lane a 32-bit word narrowed by its own `f2fmp`
             * (fshighp_color: `V2F32_TO_V2F16 r0, u2.w0, u2.w1`) */
            let k = m.uniforms.iter().position(|u| decl.is_some_and(|d| core::ptr::eq(u, d)));
            let wide = k.is_some_and(|k| prec.fp32_uniforms & 1u128.checked_shl(k as u32).unwrap_or(0) != 0);
            for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                if wide {
                    let l = f.uniform_lane(dword_off + c as u16, 32, at)?;
                    *o = f.node16(Alu::F2f16, [l, Val::Undef, Val::Undef], 1, at)?;
                    continue;
                }
                *o = f.uniform_lane(dword_off + c as u16, if int { 32 } else { 16 }, at)?;
                if let (Val::Lane(n, _), Some(u), false) = (*o, decl, int) {
                    /* a matrix's load is its column's */
                    /* an array's load is its element's */
                    f.nir.uniform_load[n as usize] =
                        match (nir::matrix_cols(u.gl_type), nir::element_load(u, dword_off)) {
                            (Some((_, _, stride)), _) => u.dword_off + (dword_off - u.dword_off) / stride * stride,
                            (None, Some((base, _))) => base,
                            (None, None) => u.dword_off,
                        };
                }
            }
        }
        /* a mediump shader's read of a vec4 array element at a run-time
         * index, Mesa's `load_ubo(0, index * 8)` then `LD_PKA.i64`
         * (docs/notes/mali-uniform-index.md; uniidx_i, uniidx_d): the
         * index an int uniform's word (the only index form a reference
         * draws: `fidx + int(t.w * 0.0)` folds to `fidx`), one such
         * read a shader; or a mediump float array's element, Mesa's
         * 16-bit `load_ubo(0, base + (index << 2))` then `LD_PKA.i16`
         * (docs/notes/mali-uniform-arrays.md; case108_uniidx: four
         * reads, each at its own int uniform). A highp shader's fp32
         * float array: the vertex stage's 32-bit `load_ubo` and
         * `LD_PKA.i32` ([`nir::uniform_idx`], uniarray_highp) */
        ir::Op::LoadUniformIdx { base_dw, index, comps, .. } if prec.highp => {
            if f.nubo >= MAX_UBO_READS {
                return Err(MaliError::UniformIndexed);
            }
            let n = nir::uniform_idx(&mut f.nir, m, base_dw, comps, lane(vals, index, 0))?;
            f.origin[n as usize] = at as u16;
            f.ubo_idx[f.nubo] = n;
            f.nubo += 1;
            for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                *o = Val::Lane(n, c as u8);
            }
        }
        ir::Op::LoadUniformIdx { base_dw, index, comps, .. } => {
            let (u, _) = uniform_extent(m, base_dw)?;
            let idx = lane(vals, index, 0);
            let int_word = matches!(idx, Val::Lane(n, 0)
                if matches!(f.nir.nodes[n as usize], NirNode { kind: Kind::Uniform { .. }, bits: 32, .. }));
            let vec4 = f.ubo_idx[..f.nubo].iter().any(|&n| f.ubo_comps(n) == 4);
            /* a vec2, vec3 or vec4 array's element read more than once,
             * every read of one array type (deqp_uniarray_dyn_vec*_fs:
             * each read's offset and `LD_PKA.i32` / `.i48` / `.i64`, as
             * case108_uniidx's float reads, [`ubo_fetch`]) */
            let same = f.ubo_idx[..f.nubo].iter().all(|&n| f.ubo_comps(n) == comps);
            let shape = match u.gl_type as u32 {
                GL_FLOAT => comps == 1 && !vec4,
                crate::gl::consts::GL_FLOAT_VEC2 => comps == 2 && same,
                crate::gl::consts::GL_FLOAT_VEC3 => comps == 3 && same,
                _ => comps == 4 && same,
            };
            if f.nubo >= MAX_UBO_READS || u.dword_off != base_dw || !shape || !int_word {
                return Err(MaliError::UniformIndexed);
            }
            let nd = NirNode {
                kind: Kind::UniformIdx { dword: base_dw, comps, stride: 0 },
                src: [idx; 3],
                bits: 16,
                width: 1,
            };
            let n = f.nir.push_node(nd)?;
            f.origin[n as usize] = at as u16;
            f.ubo_idx[f.nubo] = n;
            f.nubo += 1;
            for (c, o) in out.iter_mut().enumerate().take(comps as usize) {
                *o = Val::Lane(n, c as u8);
            }
        }
        /* `textureLod` on a cube (cases 41 and 114): `va_lower_tex`
         * replaces the direction by `build_cube_desc`'s two words in
         * either stage (pan_nir_lower_tex.c:825-829), its lanes any
         * value, a constant one an operand (case114_f.expect.json's
         * `CUBEFACE1.discard r2, 0x3F800000, r0, r1`). An implicit
         * level is the arm after the bias's */
        _ => return Ok(None),
    }
    Ok(Some(out))
}
