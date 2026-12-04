// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The merged mixed-key functions of `src/target_key.rs` against
//! `pvr::mrt_layout::layout` (the placement the end-of-tile emit uses), for
//! every colour format the key covers and every ordered list of 1 to
//! `SHC_MIXED_MAX_TARGETS` of them (docs/notes/pvr-int-mixed-targets.md,
//! sections 2 and 3: the compiler's output starts must equal mrt_layout's).
//! `pvr_mixed_key_spec` checks a hand-written model; this one checks the real
//! functions.
//!
//! For each list, with `t[i] = gles_surf_target_key(fmt[i])`:
//!
//! - (a) when `shc_mixed_layout(t)` is `Some`, `layout` over the same dword
//!   counts gives the same placement: the same register starts and span, and
//!   the same last targets spilled to tile buffers 0.. (source position 0);
//!   `shc_mixed_out_layout(t)` is that layout exactly when nothing spills;
//! - (b) when `shc_blend_key_mixed(t)` is `Some(k)`,
//!   `shc_blend_key_mixed_targets(k)` gives the list back and
//!   `shc_blend_key_is_mixed(k)` holds;
//! - (c) when `shc_mixed_layout(t)` is `None`, `layout` has no end-of-tile
//!   program for the list's spill (`LayoutError::NoProgram`): the key
//!   refuses exactly the lists the emit has no program for -- and, of four
//!   targets, every list that spills more than its last: `eot4_tb2` and
//!   `eot4_tb3` are captured, but a four-target mix is drawn in the
//!   registers or with its last in tile buffer 0 (`eot4_tb`) only (item
//!   fix-mixkey4 of plan #388);
//! - (d) `shc_blend_key_mixed` is `Some` exactly when the list has two or
//!   more targets, is not one class or layout repeated (RGB10_A2's own key
//!   repeated is a mix), and has a layout.
//!
//! HOST-ONLY: pure arithmetic, no GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mixed_layout_cross
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::pvr::mrt_layout::{layout, LayoutError, Place};
use yakogl::target_key::{
    gles_surf_target_key, shc_blend_key_is_mixed, shc_blend_key_mixed, shc_blend_key_mixed_targets, shc_mixed_layout,
    shc_mixed_out_layout, shc_target_key_dwords, SHC_MIXED_MAX_TARGETS, SHC_TARGET_KEY_RGB10A2,
};

#[derive(Default)]
struct Seen {
    lists: usize,
    placed: usize,
    spilled: usize,
    mixed_keys: usize,
    refused_mixes: usize,
    four_spills: usize,
}

fn check(fmts: &[u8], keys: &[u32], seen: &mut Seen) {
    let ctx = format!("formats {fmts:?}, keys {keys:x?}");
    let dwords: Vec<u8> = keys.iter().map(|&k| shc_target_key_dwords(k).expect("valid key") as u8).collect();
    let lay = layout(&dwords);
    let shc = shc_mixed_layout(keys);
    seen.lists += 1;

    // (a)
    if let Some(m) = shc {
        seen.placed += 1;
        seen.spilled += usize::from(m.spilled != 0);
        let l = lay.unwrap_or_else(|e| panic!("{ctx}: shc places, mrt_layout errors {e:?}"));
        assert_eq!((l.output_regs, l.tile_buffers), (m.span, m.spilled), "{ctx}: registers and spill");
        let in_regs = keys.len() - usize::from(m.spilled);
        for (i, &s) in m.start.iter().enumerate().take(keys.len()) {
            let want = if i < in_regs {
                Place::Register { first: s }
            } else {
                Place::TileBuffer { index: (i - in_regs) as u8 }
            };
            assert_eq!(l.place[i], want, "{ctx}: target {i}");
            assert_eq!(l.place[i].source_pos(), s, "{ctx}: target {i}'s source position");
        }
        for &s in &m.start[keys.len()..] {
            assert_eq!(s, 0, "{ctx}: unused start");
        }
        let regs_only = (m.spilled == 0).then_some((m.start, m.span));
        assert_eq!(shc_mixed_out_layout(keys), regs_only, "{ctx}: the register-only layout");
    }

    // (b)
    let mixed = shc_blend_key_mixed(keys);
    if let Some(k) = mixed {
        seen.mixed_keys += 1;
        let (back, n) = shc_blend_key_mixed_targets(k).unwrap_or_else(|| panic!("{ctx}: key {k:#x} does not decode"));
        assert_eq!(&back[..n], keys, "{ctx}: round trip");
        assert!(shc_blend_key_is_mixed(k), "{ctx}: is_mixed");
    }

    // (c)
    if shc.is_none() && keys.len() == 4 {
        seen.four_spills += 1;
        assert!(lay.is_ok_and(|l| l.tile_buffers > 1), "{ctx}: shc refuses four, mrt_layout gives {lay:?}");
        assert_eq!(shc_mixed_out_layout(keys), None, "{ctx}");
    } else if shc.is_none() {
        seen.refused_mixes += 1;
        assert!(matches!(lay, Err(LayoutError::NoProgram { .. })), "{ctx}: shc refuses, mrt_layout gives {lay:?}");
        assert_eq!(shc_mixed_out_layout(keys), None, "{ctx}");
    }

    // (d)
    /* any list of differing classes is a mix, with or without an integer
     * layout (item fix-float-mix); so is a list of RGB10_A2 alone, which no
     * one-class key of several targets carries (item rgb10a2-mrt) */
    let all_same = keys.iter().all(|&k| k == keys[0]) && keys[0] != SHC_TARGET_KEY_RGB10A2;
    let expect = keys.len() >= 2 && !all_same && shc.is_some();
    assert_eq!(mixed.is_some(), expect, "{ctx}: mixed key presence");
}

fn walk(formats: &[(u8, u32)], fmts: &mut Vec<u8>, keys: &mut Vec<u32>, seen: &mut Seen) {
    if !fmts.is_empty() {
        check(fmts, keys, seen);
    }
    if fmts.len() == SHC_MIXED_MAX_TARGETS {
        return;
    }
    for &(f, k) in formats {
        fmts.push(f);
        keys.push(k);
        walk(formats, fmts, keys, seen);
        fmts.pop();
        keys.pop();
    }
}

#[test]
fn mixed_functions_agree_with_mrt_layout_for_every_format_list() {
    let formats: Vec<(u8, u32)> = (0..=255u8).filter_map(|f| gles_surf_target_key(f).map(|k| (f, k))).collect();
    assert!(formats.len() >= 10, "only {} formats have a target key", formats.len());
    let mut seen = Seen::default();
    walk(&formats, &mut Vec::new(), &mut Vec::new(), &mut seen);
    let n = formats.len();
    assert_eq!(seen.lists, n + n * n + n * n * n + n * n * n * n);
    // Every branch ran: every list places but the four-target lists that
    // spill more than their last, some
    // of them with a spill, some become mixed keys. No list of up to three
    // targets is without a program for its spill (`eot2_tb1`, `eot3_tb`,
    // `eot3_tb12`).
    assert!(seen.four_spills > 0, "no four-target spill");
    assert_eq!(seen.placed + seen.four_spills, seen.lists, "a list without a layout");
    assert!(seen.spilled > 0, "no list spilled");
    assert!(seen.mixed_keys > 0, "no mixed key");
    assert_eq!(seen.refused_mixes, 0, "a refused list");
}
