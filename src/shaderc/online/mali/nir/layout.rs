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
//! The varyings' words: fill, runs and the compact layout.

use super::*;

/// `fs_assign_slot_groups` (nir_opt_varyings.c:5228-5290, documented at
/// :419-425) over the stored lanes in scalar slot order, `(location, lane,
/// convergent)`: the interpolated lanes take the first scalar slots in
/// their order, then the convergent ones fill the words left free in the
/// last interpolated vec4 (interpolated, stored as they are:
/// deqp_posvary_tex_uniform_w's uniform alpha), and those left over are
/// flat in vec4s of their own after them (`FMA x, 0, x`, `.src_flat32`;
/// deqp_posvary_flat_sep_kau_bs26's `e` at word 4 after a full vec4). With
/// no interpolated lane all are flat (varyconst_*). A convergent lane laid
/// out before an interpolated one moves after it (deqp_varylink2_vec_uniform's
/// `vec4(i + h, g, f, b)`: `g` at word 3; deqp_posvary_flat_sep_vec4_bs51's
/// uniform vec4 `a` at words 1-3 and its w flat at word 4, after the float
/// `b`). `words[i]` is lane `i`'s word. The convergent lanes left
/// interpolated, as `location * 4 + lane` bits; [`super::super::nir_fs`]'s `layout`
/// applies the same rule to the same lanes.
pub(in super::super) fn fill(lanes: &[(u8, u8, bool)], words: &mut [u8]) -> Result<u64, MaliError> {
    let interp = lanes.iter().filter(|l| !l.2).count();
    let free = if interp == 0 { 0 } else { (4 - interp % 4) % 4 };
    let (mut i, mut c) = (0usize, 0usize);
    let mut filled = 0u64;
    for (k, l) in lanes.iter().enumerate() {
        let w = if l.2 {
            if c < free {
                filled |= 1 << (l.0 as u32 * 4 + l.1 as u32);
            }
            c += 1;
            interp + c - 1
        } else {
            i += 1;
            i - 1
        };
        *words.get_mut(k).ok_or(MaliError::VaryingLocation)? =
            u8::try_from(w).map_err(|_| MaliError::VaryingLocation)?;
    }
    Ok(filled)
}

/// The runs of one varying's components at consecutive words, `(byte
/// offset, components)`, in component order: one varying record each
/// ([`super::super::VaryingSlot`]; a varying of which a lane [`fill`] moved is in
/// more than one place). `words[c]` is component `c`'s word, None when it is
/// not stored.
pub(in super::super) fn runs(words: [Option<u8>; 4]) -> ([(u16, u8); 4], usize) {
    let mut out = [(0u16, 0u8); 4];
    let mut n = 0;
    let mut last: Option<u8> = None;
    for (c, w) in words.iter().enumerate() {
        let Some(w) = *w else { continue };
        match last {
            Some(p) if n > 0 && w == p.wrapping_add(1) => out[n - 1].1 |= 1 << c,
            _ => {
                out[n] = (4 * u16::from(w), 1 << c);
                n += 1;
            }
        }
        last = Some(w);
    }
    (out, n)
}

/// Mesa's link keeps only the components the fragment shader reads
/// (`compact_varyings`, the fragment side's nir_fs.rs `layout`): each
/// component read, in layout order, takes the next scalar slot. Without
/// `reads` every component is stored where the layout puts it.
pub(super) fn compact_layout(vs: &mut Nir<'_>, reads: Option<&[(u8, u8)]>) {
    let Some(reads) = reads else {
        for k in 0..vs.nvar {
            vs.masks[k] = (1 << vs.varyings[k].comps) - 1;
        }
        return;
    };
    let mut s = 0u16;
    for k in 0..vs.nvar {
        let v = &mut vs.varyings[k];
        let full = (1u8 << v.comps) - 1;
        let mask = reads.iter().find(|r| r.0 == v.location).map_or(0, |r| r.1 & full);
        vs.masks[k] = mask;
        v.offset = 4 * s;
        s += mask.count_ones() as u16;
    }
}

/// One word's store, after its address: `first` says the word is its
/// output's first (whose `iadd` keeps the constant second).
pub(super) fn store(vs: &mut Nir<'_>, out: u8, lea: u16, word: u8, first: bool, data: Val) -> Result<(), MaliError> {
    let addr = if word == 0 {
        Val::Undef
    } else {
        Val::Lane(vs.push(Kind::Addr { out, word, swapped: first }, [Val::Lane(lea, 0), Val::Undef, Val::Undef])?, 0)
    };
    vs.push(Kind::Store { out, word }, [data, addr, Val::Undef])?;
    Ok(())
}
