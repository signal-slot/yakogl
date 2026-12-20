// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The varying rows of a stage: which register and lanes each varying is
//! in (docs/notes/gc-varying-packing.md).
//!
//! The GC7000 moves varyings in vec4 rows: the vertex shader's output
//! registers, the rows the primitive assembly stores per vertex
//! (`VS_OUTPUT_COUNT`, `PA_VS_OUTPUT_COUNT`) and the fragment shader's input
//! registers. A varying narrower than four components used to take a row
//! of its own. Mesa's GL linker packs them into shared rows before etnaviv
//! sees them (Mesa 26.2.1 src/compiler/glsl/gl_nir_link_varyings.c
//! `varying_matches_assign_locations`, line 2829, and
//! gl_nir_lower_packed_varyings.c); this file is that packing for our
//! compiler.
//!
//! - A **vertex shader** packs every varying it writes, by the rule in
//!   [`pack_outputs`]. It is compiled alone, so the rule reads only its
//!   own declarations.
//! - A **fragment shader** compiled alone packs the varyings it reads by
//!   the same rule, so with the same varyings in the same order its rows
//!   are the vertex shader's. When they are not, the link compiles it again
//!   with the vertex shader's rows (`shaderc::viv_rows::VivRows`).

use super::super::arena::{AVec, Arena};
use super::super::ir;
use super::SelectError;

/// Where one varying location is: its row register and first lane, and
/// whether other varyings share the register.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Place {
    pub reg: u8,
    pub lane: u8,
    pub shared: bool,
}

/// No place: a location the stage does not read or write.
pub(super) const NO_PLACE: Place = Place { reg: u8::MAX, lane: 0, shared: false };

/// One place per location (`ir::IoDecl::location`, a `u8`).
pub(super) const LOCATIONS: usize = 256;

/// Packing on (host tests only: a test compiles the same program packed and
/// unpacked and compares what the two draw, tests/gc_varying_rows.rs).
#[cfg(feature = "host-test")]
static PACKING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);

/// Turn the vertex shader's packing off or on (host tests only); returns
/// what it was. A record compiled before keeps its layout.
#[cfg(feature = "host-test")]
pub fn set_varying_packing(on: bool) -> bool {
    PACKING.swap(on, core::sync::atomic::Ordering::Relaxed)
}

/// A varying the rule may put in a row with others: one location, two or
/// three components or one, and not an element of an array or a matrix
/// column (each stays a row of its own, as their reads may be indexed).
fn packable(d: &ir::IoDecl<'_>, columns: u8) -> bool {
    #[cfg(feature = "host-test")]
    if !PACKING.load(core::sync::atomic::Ordering::Relaxed) {
        return false;
    }
    columns == 1 && d.components < 4 && !d.name.contains('[')
}

/// Varyings that may share a row: the same interpolation and the same
/// kind of number. Mesa keeps flat apart from smooth and integers apart
/// from floats unless both are flat (gl_nir_link_varyings.c:2654,
/// `varying_matches_compute_packing_class`); we keep integers apart even
/// when flat, which costs a row at most. `centroid` is its own `interp`
/// value (`ir::INTERP_CENTROID`), so it never shares with smooth.
fn class(d: &ir::IoDecl<'_>) -> (u8, bool) {
    let integer = matches!(
        d.gl_type,
        0x1404 | 0x1405 | 0x8b53..=0x8b55 | 0x8dc6..=0x8dc8 | 0x8b56..=0x8b59 /* int, uint, bool and vectors */
    );
    (d.interp, integer)
}

/// The vertex shader's rows: every varying `used` says it writes, packed.
///
/// The rule is first fit, widest first, within a packing class. Mesa sorts
/// by packing class and then by `packing_order` (vec4, vec2, scalar, vec3:
/// gl_nir_link_varyings.c:2386 and 2696) and lets a varying straddle two
/// rows (`varying_matches_assign_locations`, line 2829). Here a varying
/// never straddles, so each one is a register and lanes of one row, and the
/// vec3s go first so that a scalar can fill each of their rows:
///
/// 1. A varying that may not share a row ([`packable`]) takes one of its
///    own per location.
/// 2. Within a [`class`], the three-component varyings each open a row,
///    then each two-component one goes into the first row of its class
///    with two lanes free (else a new row), then each scalar into the first
///    row with a lane free (else a new row). Ties keep declaration order.
///    A varying never crosses from one row into the next.
/// 3. The rows are numbered from register 1 in the order of their first
///    varying's declaration, and each varying takes the lanes after the
///    ones placed in its row before it.
///
/// So a shader whose rows all hold one varying gets register `k + 1` for
/// its `k`-th varying, at lane x: the layout every shader had before
/// packing. `columns` is a declaration's location count.
pub(super) fn pack_outputs<'a>(
    arena: &'a Arena<'a>,
    decls: &[ir::IoDecl<'_>],
    used: impl Fn(&ir::IoDecl<'_>) -> bool,
    columns: impl Fn(&ir::IoDecl<'_>) -> u8,
) -> Result<&'a [Place], SelectError> {
    /* A row while it fills: its class (None for a row of its own), the
     * lanes taken, its first varying's declaration index, and its
     * register once numbered. */
    #[derive(Clone, Copy)]
    struct Row {
        class: Option<(u8, bool)>,
        used: u8,
        first: usize,
        members: u8,
    }
    let mut rows: AVec<'a, Row> = AVec::new();
    /* per declaration: (row, lane) of its first location */
    let at = arena.alloc_filled(decls.len(), (usize::MAX, 0u8))?;
    let varying = |d: &ir::IoDecl<'_>| d.kind == ir::IoKind::Varying && used(d);
    for (k, d) in decls.iter().enumerate() {
        if varying(d) && !packable(d, columns(d)) {
            for _ in 0..columns(d) {
                rows.push(arena, Row { class: None, used: 4, first: k, members: 1 })?;
            }
            at[k] = (rows.len() - columns(d) as usize, 0);
        }
    }
    for width in [3u8, 2, 1] {
        for (k, d) in decls.iter().enumerate() {
            if !varying(d) || !packable(d, columns(d)) || d.components != width {
                continue;
            }
            let c = Some(class(d));
            let r = match rows.as_slice().iter().position(|r| r.class == c && r.used + width <= 4) {
                Some(r) => r,
                None => {
                    rows.push(arena, Row { class: c, used: 0, first: k, members: 0 })?;
                    rows.len() - 1
                }
            };
            let row = &mut rows.as_mut_slice()[r];
            at[k] = (r, row.used);
            row.used += width;
            row.members += 1;
            row.first = row.first.min(k);
        }
    }
    /* number the rows by their first declaration (a stable order: two rows
     * of one declaration are its columns, in order) */
    let order = arena.alloc_filled(rows.len(), 0usize)?;
    for (i, o) in order.iter_mut().enumerate() {
        *o = i;
    }
    order.sort_unstable_by_key(|&i| (rows[i].first, i));
    let reg_of = arena.alloc_filled(rows.len(), 0u8)?;
    for (n, &i) in order.iter().enumerate() {
        if n + 1 > crate::shaderc::SHC_VIV_MAX_IO {
            return Err(SelectError::TooManyIo { got: n + 1, max: crate::shaderc::SHC_VIV_MAX_IO });
        }
        reg_of[i] = (n + 1) as u8;
    }
    let places = arena.alloc_filled(LOCATIONS, NO_PLACE)?;
    for (k, d) in decls.iter().enumerate() {
        let (r, lane) = at[k];
        if r == usize::MAX {
            continue;
        }
        for j in 0..columns(d) {
            let row = r + usize::from(j) * usize::from(!packable(d, columns(d)));
            places[usize::from(d.location.saturating_add(j))] =
                Place { reg: reg_of[row], lane, shared: rows[row].members > 1 };
        }
    }
    Ok(places)
}

/// The fragment shader's rows from the link's plan: each varying location
/// the plan names at its row's register (the row plus 1) and lane. A
/// location the plan does not name has no place.
pub(super) fn plan_inputs<'a>(
    arena: &'a Arena<'a>,
    plan: &crate::shaderc::viv_rows::VivRows,
) -> Result<&'a [Place], SelectError> {
    let places = arena.alloc_filled(LOCATIONS, NO_PLACE)?;
    for (loc, row, lane) in plan.places() {
        places[usize::from(loc)] = Place { reg: row + 1, lane, shared: true };
    }
    Ok(places)
}

/// An io list in row order: the entries of `list` sorted by register and
/// lane, as the record lists them (`shaderc::viv_rows`, each entry takes the
/// lanes after the ones before it in its row). With `pad_rows` (a fragment
/// shader compiled with the link's rows, that many of them), a padding
/// entry (`SHC_VIV_PAD_SLOT`) stands for the lanes of a row before an entry
/// that the shader does not read, and for a row it reads nothing of.
/// `place` gives an entry's lane by its location.
pub(super) fn in_row_order<'a>(
    arena: &'a Arena<'a>,
    list: &[super::super::abi::IoReg<'a>],
    places: &[Place],
    pad_rows: Option<usize>,
) -> Result<&'a [super::super::abi::IoReg<'a>], SelectError> {
    use super::super::abi::IoReg;
    let lane = |io: &IoReg<'_>| places.get(usize::from(io.slot)).map_or(0, |p| p.lane);
    let sorted = arena.alloc_copy(list)?;
    sorted.sort_unstable_by_key(|io| (io.reg, lane(io), io.slot));
    let Some(rows) = pad_rows else {
        return Ok(sorted);
    };
    let pad = |reg: u8, components: u8, interp: u8| IoReg {
        reg,
        slot: crate::shaderc::SHC_VIV_PAD_SLOT,
        components,
        interp,
        name: "",
        gl_type: 0,
    };
    let mut out: AVec<'a, IoReg<'a>> = AVec::new();
    let mut k = 0usize;
    for reg in 1..=rows as u8 {
        let mut at = 0u8;
        let mut any = false;
        while k < sorted.len() && sorted[k].reg == reg {
            let io = sorted[k];
            let l = lane(&io);
            if l > at {
                out.push(arena, pad(reg, l - at, io.interp))?;
            }
            out.push(arena, io)?;
            at = l + io.components;
            any = true;
            k += 1;
        }
        if !any {
            out.push(arena, pad(reg, 1, ir::INTERP_SMOOTH))?;
        }
    }
    /* entries past the plan's rows (none today: gl_PointCoord is added
     * after this) keep their order */
    while k < sorted.len() {
        out.push(arena, sorted[k])?;
        k += 1;
    }
    Ok(out.into_slice())
}
