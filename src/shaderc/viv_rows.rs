// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GC7000's packed varying rows at the link (docs/notes/gc-varying-packing.md).
//!
//! The vertex shader packs the varyings it writes into shared vec4 rows at
//! its own compile (`online/select/varying_rows.rs`). A fragment shader is
//! compiled alone and packs the varyings it reads by the same rule; when
//! that is not the vertex shader's layout (other varyings, or another
//! order), the link compiles it again with a [`VivRows`]: which row and
//! lane each of its varyings is in. The plan is made from the two records
//! ([`VivRows::of_link`]) and can be read back from the record it made
//! ([`VivRows::of_fragment`]), so a variant compiled again from that record
//! (another blend or sampler key) keeps the layout, and its record key is
//! the same function of the record on the online and the precompiled path.

use crate::shaderc::{ShcViv, SHC_VIV_MAX_IO};

/// What `ShcVivIo::slot` counts from for a varying: Mesa's `VARYING_SLOT_VAR0`
/// (online/abi.rs).
const VARYING_SLOT_VAR0: u8 = 32;

/// The most varyings a plan places: one per lane of the most rows.
pub const MAX_PLACES: usize = SHC_VIV_MAX_IO * 4;

/// Where a fragment shader's varyings are in its input rows
/// (docs/notes/gc-varying-packing.md). Each place is a varying location of
/// the fragment shader and its row (from 0; the input register is the row
/// plus 1) and first lane. [`VivRows::NONE`] is the layout with no shared
/// row: one row per varying, in the order it declares them, at lane x.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct VivRows {
    /// The rows the plan has; `gl_PointCoord` is the row after them.
    rows: u8,
    n: u8,
    /// `(location, row << 2 | lane)`, sorted by location.
    places: [(u8, u8); MAX_PLACES],
}

impl VivRows {
    pub const NONE: VivRows = VivRows { rows: 0, n: 0, places: [(0, 0); MAX_PLACES] };

    pub fn is_none(&self) -> bool {
        self.rows == 0
    }

    /// The rows the plan has.
    pub fn rows(&self) -> usize {
        usize::from(self.rows)
    }

    /// The row and first lane of the fragment shader's varying at `location`.
    pub fn place(&self, location: u8) -> Option<(u8, u8)> {
        let places = &self.places[..usize::from(self.n)];
        let k = places.binary_search_by_key(&location, |p| p.0).ok()?;
        Some((places[k].1 >> 2, places[k].1 & 3))
    }

    /// Every place, by location: `(location, row, lane)`.
    pub fn places(&self) -> impl Iterator<Item = (u8, u8, u8)> + '_ {
        self.places[..usize::from(self.n)].iter().map(|&(l, p)| (l, p >> 2, p & 3))
    }

    /// A plan of `rows` rows from `(location, row, lane)` places, or None
    /// when one is out of range or two share a location.
    pub fn from_places(rows: usize, places: impl Iterator<Item = (u8, u8, u8)>) -> Option<VivRows> {
        if rows == 0 || rows > SHC_VIV_MAX_IO {
            return None;
        }
        let mut p = VivRows { rows: rows as u8, ..VivRows::NONE };
        for (loc, row, lane) in places {
            if usize::from(p.n) == MAX_PLACES || usize::from(row) >= rows || lane > 3 {
                return None;
            }
            p.places[usize::from(p.n)] = (loc, row << 2 | lane);
            p.n += 1;
        }
        let places = &mut p.places[..usize::from(p.n)];
        places.sort_unstable_by_key(|e| e.0);
        if places.windows(2).any(|w| w[0].0 == w[1].0) {
            return None;
        }
        Some(p)
    }

    /// The bytes the record key chains for the plan: the row count, then
    /// each place.
    pub fn key_bytes(&self, out: &mut [u8; 1 + 2 * MAX_PLACES]) -> usize {
        out[0] = self.rows;
        for (k, &(l, p)) in self.places[..usize::from(self.n)].iter().enumerate() {
            out[1 + 2 * k] = l;
            out[2 + 2 * k] = p;
        }
        1 + 2 * usize::from(self.n)
    }

    /// The plan a fragment shader's record was compiled with, read back from
    /// its input list (or its own packing, compiled alone): NONE when every
    /// varying has a row of its own at lane x, else every varying's row and
    /// lane, and the rows before `gl_PointCoord`'s.
    pub fn of_fragment(viv: &ShcViv) -> VivRows {
        let packed = crate::shaderc::viv_rows(viv.inputs()).any(|r| r.end - r.first > 1);
        if !packed {
            return VivRows::NONE;
        }
        VivRows::of_list(viv)
    }

    /// The plan a fragment shader's record holds, written out even when no
    /// row is shared: every varying at the row and lane its input list
    /// gives it. For a record with no shared row this is the explicit
    /// row-per-varying plan, which [`VivRows::of_link`] gives a fragment
    /// shader whose own packing would share a row the vertex shader's rows
    /// keep apart (`Compiled::viv_rows_unshared`, online/backend.rs); NONE
    /// for a record that reads no varying.
    pub fn of_list(viv: &ShcViv) -> VivRows {
        let list = viv.inputs();
        let varying = |i: usize| !list[i].is_pad() && list[i].slot >= VARYING_SLOT_VAR0;
        let rows = crate::shaderc::viv_rows(list).filter(|r| (r.first..r.end).any(|i| list[i].is_pad() || varying(i)));
        let n_rows = rows.count();
        let places = (0..list.len())
            .filter(|&i| varying(i))
            .map(|i| (list[i].slot - VARYING_SLOT_VAR0, list[i].reg - 1, crate::shaderc::viv_lane(list, i)));
        VivRows::from_places(n_rows, places).unwrap_or(VivRows::NONE)
    }
}

/// The plan of the link of `vs` and `fs` on the GC7000 (docs/notes/gc-
/// varying-packing.md): `fs` is a fragment shader compiled alone. Its
/// varyings are put in the rows and lanes the
/// vertex shader writes them in, a row of the fragment shader for each row
/// of the vertex shader it reads from, in the order it first reads them.
/// NONE when every varying is in a vertex row of its own, at lane x, and
/// `fs` keeps every varying in a row of its own as well; the
/// link compares the plan with `VivRows::of_fragment(fs)` and keeps `fs`
/// when they are the same. A varying the vertex shader does not
/// write is left out (the link reads it as 0, or refuses the program).
#[cfg(feature = "gpu-vivante")]
impl VivRows {
    pub fn of_link(vs: &crate::shaderc::ShcShader, fs: &crate::shaderc::ShcShader) -> VivRows {
        let (outs, ins) = (vs.viv.outputs(), fs.viv.inputs());
        let mut vs_regs = [0u8; SHC_VIV_MAX_IO];
        let mut n_rows = 0usize;
        let mut places = [(0u8, 0u8, 0u8); SHC_VIV_MAX_IO];
        let mut n = 0usize;
        let mut moved = false;
        for (i, io) in ins.iter().enumerate() {
            if io.is_pad() || io.slot < VARYING_SLOT_VAR0 {
                continue;
            }
            let name = crate::shaderc::viv_in_name(fs, i);
            let Some(j) = (0..outs.len()).find(|&j| crate::shaderc::viv_out_name(vs, j) == name) else {
                continue;
            };
            let (reg, lane) = (outs[j].reg, crate::shaderc::viv_lane(outs, j));
            let row = match vs_regs[..n_rows].iter().position(|&r| r == reg) {
                Some(row) => {
                    moved = true;
                    row
                }
                None => {
                    vs_regs[n_rows] = reg;
                    n_rows += 1;
                    n_rows - 1
                }
            };
            moved |= lane != 0;
            places[n] = (io.slot - VARYING_SLOT_VAR0, row as u8, lane);
            n += 1;
        }
        /* Every varying in a vertex row of its own, at lane x: the
         * row-per-varying layout. NONE stands for it only when the fragment
         * shader's own packing is that layout too: compiled with NONE, a
         * fragment shader packs what it reads by itself, and two varyings
         * the vertex shader keeps in two rows would then share one
         * (dEQP-GLES2 shaders.random.exponential.fragment.66: d, i, k, l
         * fill the vertex shader's first row and q opens the second; the
         * fragment shader reads only d and q, and packed them as one row).
         * Otherwise the plan is written out, one row per varying. */
        if !moved && VivRows::of_fragment(&fs.viv).is_none() {
            return VivRows::NONE;
        }
        VivRows::from_places(n_rows, places[..n].iter().copied()).unwrap_or(VivRows::NONE)
    }
}
