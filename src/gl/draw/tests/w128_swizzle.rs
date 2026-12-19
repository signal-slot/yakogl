// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! the 128-bit swizzle guard (wide128_swizzle_refusal).

use super::*;

const R: backend::GlesSwizzle = GLES_SWIZZLE_RED;
const G: backend::GlesSwizzle = GLES_SWIZZLE_GREEN;
const B: backend::GlesSwizzle = GLES_SWIZZLE_BLUE;
const A: backend::GlesSwizzle = GLES_SWIZZLE_ALPHA;

fn bind(swizzle: [backend::GlesSwizzle; 4], no_alpha: bool) -> GlesTextureBind {
    let mut t = GlesTextureBind::ZERO;
    t.swizzle = swizzle;
    t.no_alpha = no_alpha as _;
    t
}

fn refusal(t: GlesTextureBind, keyed: bool, wide: bool) -> Option<&'static str> {
    let mut k = [None; shaderc::online::vivante::wide128::UNITS];
    k[t.unit as usize] = keyed.then_some(1);
    wide128_swizzle_refusal(&[t], &k, |_| wide)
}

#[test]
fn identity_passes() {
    assert_eq!(refusal(bind([GLES_SWIZZLE_SAME; 4], false), true, true), None);
    assert_eq!(refusal(bind([R, G, B, A], false), true, true), None);
    assert_eq!(refusal(bind([GLES_SWIZZLE_SAME; 4], true), true, true), None);
    assert_eq!(refusal(bind([R, G, B, A], true), true, true), None);
    assert_eq!(refusal(bind([R, G, B, GLES_SWIZZLE_ONE], true), true, true), None);
}

#[test]
fn unjoinable_is_refused_by_name() {
    let why = refusal(bind([B, G, R, A], false), true, true).expect("BGRA crosses the planes");
    assert!(why.contains("texture swizzle is not joined"), "{why}");
    for lane in 0..4 {
        for c in [GLES_SWIZZLE_ZERO, GLES_SWIZZLE_ONE] {
            let mut s = [R, G, B, A];
            s[lane] = c;
            assert!(refusal(bind(s, false), true, true).is_some(), "lane {lane} on {c}");
            /* a texture with no alpha: only ONE on alpha is the identity */
            let joined = lane == 3 && c == GLES_SWIZZLE_ONE;
            assert_eq!(refusal(bind(s, true), true, true).is_none(), joined, "no_alpha lane {lane} on {c}");
        }
    }
    assert!(refusal(bind([R, G, B, GLES_SWIZZLE_ZERO], true), true, true).is_some());
    assert!(refusal(bind([A, G, B, A], true), true, true).is_some());
}

#[test]
fn unkeyed_or_narrow_is_never_refused() {
    let bgra = bind([B, G, R, A], false);
    assert_eq!(refusal(bgra, false, true), None, "no companion slot");
    assert_eq!(refusal(bgra, true, false), None, "not a 128-bit binding");
}
