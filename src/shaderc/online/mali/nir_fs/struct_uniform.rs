// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The struct-member uniform words of a mediump fragment shader as Mesa
//! reads them (plan #494's contract F-FU1, tests/mali_c1_ffu1.rs). Mesa
//! keeps a struct's float members fp32 and loads each word alone; two
//! loads of words next to each other in the block are joined
//! (`nir_opt_load_store_vectorize`), and only then are their narrowings
//! one `V2F32_TO_V2F16`. Words apart are narrowed alone, the later
//! operand's first (linkage.uniform_struct_vec4_float's `val.b + val.a.x`:
//! `FADD.f32 r0.h0, u2.w0, 0x0.neg` of `val.a.x`, `FADD.f32 r1.h0, u2.w1,
//! 0x0.neg` of `val.b`, then `FADD.v2f16 r0, r1^.h00, r0^.h00`).

use super::*;

/// The walk's pairs of two struct-member words apart (instr_arith.rs: an
/// `fadd` of two narrowed uniforms, one `f2f16` of two lanes) are split
/// into the two narrowings Mesa has: lane 1's where the pair stood, lane
/// 0's right after it. Refused as before (`MaliError::FsUniform`): a pair
/// that is a colour lane itself, more pairs than the references have, and
/// a shader that reads a member's word in any other operation (the chains
/// of `uniform_api.*.multiple_nested_structs_arrays`).
pub fn split_member_pairs(f: &mut Fs<'_>, m: &Module<'_>) -> Result<(), MaliError> {
    /* a block dword of a struct's float member (not a built-in's) */
    let member = |d: u16| {
        m.uniforms.iter().any(|u| {
            u.dword_off != crate::shaderc::SHC_UNIFORM_NO_BLOCK
                && u.name.contains('.')
                && !u.name.starts_with("gl_")
                && super::super::is_float_uniform(u.gl_type)
                && d >= u.dword_off
                && d < u.dword_off + u.dwords.max(1)
        })
    };
    let word = |f: &Fs<'_>, v: Val| match v {
        Val::Lane(u, _) => match f.nir.nodes[u as usize] {
            NirNode { kind: Kind::Uniform { dword, .. }, bits: 32, .. } if member(dword) => Some(dword),
            _ => None,
        },
        _ => None,
    };
    /* the narrowings made here; more pairs than a reference has are refused */
    let mut made = [u16::MAX; 4];
    let mut nmade = 0;
    let mut k = 0;
    while k < f.nir.len {
        let p = f.nir.order[k];
        k += 1;
        let NirNode { kind: Kind::Alu(Alu::F2f16), bits: 16, width: 2, src: [a, b, _] } = f.nir.nodes[p as usize]
        else {
            continue;
        };
        let (Some(da), Some(db)) = (word(f, a), word(f, b)) else { continue };
        if da.abs_diff(db) == 1 {
            continue;
        }
        if f.colour.is_some_and(|c| c.iter().any(|v| matches!(*v, Val::Lane(n, _) if n == p))) {
            return Err({ std::eprintln!("CFTRACE FsUniform {}:{}", file!(), line!()); MaliError::FsUniform });
        }
        let u = Val::Undef;
        f.nir.nodes[p as usize] = NirNode { kind: Kind::Alu(Alu::F2f16), src: [b, u, u], bits: 16, width: 1 };
        let q = f.nir.push_node(NirNode { kind: Kind::Alu(Alu::F2f16), src: [a, u, u], bits: 16, width: 1 })?;
        /* the new node stands right after the pair's, in its block */
        let len = f.nir.len;
        f.nir.order[k..len].rotate_right(1);
        f.nir.block[q as usize] = f.nir.block[p as usize];
        f.origin[q as usize] = f.origin[p as usize];
        f.pass[q as usize] = f.pass[p as usize];
        for id in 0..f.nir.n {
            if id == p as usize || id == q as usize {
                continue;
            }
            for s in f.nir.nodes[id].src.iter_mut() {
                match *s {
                    Val::Lane(n, 0) if n == p => *s = Val::Lane(q, 0),
                    Val::Lane(n, 1) if n == p => *s = Val::Lane(p, 0),
                    _ => {}
                }
            }
        }
        if nmade + 2 > made.len() {
            return Err({ std::eprintln!("CFTRACE FsUniform {}:{}", file!(), line!()); MaliError::FsUniform });
        }
        (made[nmade], made[nmade + 1]) = (p, q);
        nmade += 2;
        k += 1;
    }
    /* words apart the walk did not pair, or a member's word read by
     * another operation beside them (one something reads: the walk's own
     * narrowing of each word is left behind, dead): no reference reads
     * them so */
    let read = |f: &Fs<'_>, id: u16| {
        f.colour.is_some_and(|c| c.iter().any(|v| matches!(*v, Val::Lane(n, _) if n == id)))
            || f.nir.order[..f.nir.len]
                .iter()
                .any(|&r| f.nir.nodes[r as usize].src.iter().any(|v| matches!(*v, Val::Lane(n, _) if n == id)))
    };
    let other = f.nir.order[..f.nir.len].iter().any(|&id| {
        !made[..nmade].contains(&id)
            && f.nir.nodes[id as usize].src.iter().any(|&v| word(f, v).is_some())
            && read(f, id)
    });
    if nmade == 0 || other {
        return Err({ std::eprintln!("CFTRACE FsUniform {}:{}", file!(), line!()); MaliError::FsUniform });
    }
    Ok(())
}
