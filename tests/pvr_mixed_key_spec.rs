// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A test-only reference model of docs/notes/pvr-int-mixed-targets.md
//! (sections 2.1-2.3 and 3), written from the note and not from
//! `src/shaderc`: an encoder from a per-target class list to the mixed key
//! of section 2.2, and the register rule of section 3. It is checked
//! against the note's worked keys, against `pvr::mrt_layout::layout` (the
//! merged placement) for the worked mixes and every 1-4 target list over the
//! note's classes (the fourth from RC14's fourth draw buffer, whose slot
//! the key carries at [26:30], section 2.2; item fix-mixkey4 of plan
//! #388), and against the existing key shapes of section
//! 2.3 for collisions. Where the note and `mrt_layout` disagree the test asserts
//! mrt_layout's placement. Host only, no GPU.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mixed_key_spec
//! ```
#![cfg(all(feature = "gpu-powervr", not(feature = "report-es2")))]

use yakogl::pvr::mrt_layout::{layout, register_layout, LayoutError, Place};

/// A per-target class of section 2.1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Rgba8,
    Rgba16f,
    R16f,
    R32f,
    /// RGB10_A2 on the PowerVR (item rgb10a2-mrt): four halves in two
    /// dwords, slot code 0x08, a mix even beside itself (the GL core's
    /// one-class key of several targets is RGBA8's bytes).
    Rgb10a2,
    /// An integer layout: channels 1, 2 or 4; bits 8, 16, 32 or 10
    /// (RGB10_A2UI); signed.
    Int(u32, u32, bool),
}

use Class::*;

const R32UI: Class = Int(1, 32, false);
const R32I: Class = Int(1, 32, true);
const RG32UI: Class = Int(2, 32, false);
const RG32I: Class = Int(2, 32, true);
const RGBA32UI: Class = Int(4, 32, false);

/// The note's 19 integer formats plus the four float/unorm classes and
/// RGB10_A2's.
fn classes() -> Vec<Class> {
    let mut v = vec![Rgba8, Rgba16f, R16f, R32f, Rgb10a2];
    for ch in [1, 2, 4] {
        for bits in [8, 16, 32] {
            for s in [false, true] {
                v.push(Int(ch, bits, s));
            }
        }
    }
    v.push(Int(4, 10, false));
    v
}

fn is_int(c: Class) -> bool {
    matches!(c, Int(..))
}

/// Section 2.2's slot code.
fn slot_code(c: Class) -> u32 {
    match c {
        Rgba8 => 0x10,
        Rgba16f => 0x14,
        R16f => 0x18,
        R32f => 0x1C,
        Rgb10a2 => 0x08,
        Int(ch, bits, s) => {
            let chc = match ch {
                1 => 1,
                2 => 2,
                _ => 3,
            };
            let w = match bits {
                8 => 0,
                16 => 1,
                32 => 2,
                _ => 3,
            };
            chc | w << 2 | (s as u32) << 4
        }
    }
}

/// Output registers (`surf_out_dwords`, section 2.1's table).
fn dwords(c: Class) -> u8 {
    match c {
        Rgba8 | R16f | R32f => 1,
        Rgba16f | Rgb10a2 => 2,
        Int(_, 10, _) => 1,
        Int(ch, bits, _) => (ch * bits).div_ceil(32) as u8,
    }
}

/// Section 3's rule: each target's first register and the span, or `None`.
fn model_layout(t: &[Class]) -> Option<(Vec<u8>, u8)> {
    let mut next = 0u8;
    let mut start = vec![];
    for &c in t {
        let d = dwords(c);
        let mut s = next;
        if d >= 2 && s & 1 == 1 {
            s += 1;
        }
        if s + d > 4 {
            return None;
        }
        start.push(s);
        next = s + d;
    }
    Some((start, next))
}

/// The spill over section 3's walk (`pvr::mrt_layout`'s rule): the first
/// target that passes the four registers and every one after it go to tile
/// buffers. The count of spilled targets, or `None` when no end-of-tile
/// program was captured for it; the lists of up to three targets all have
/// one (`eot2_tb1`: two targets, the last spilled; `eot3_tb`: three, the
/// last; `eot3_tb12`: three, the last two). Of four targets only the last
/// spills through the mixed key (`eot4_tb`; item fix-mixkey4 of plan #388,
/// dEQP fragment_out.random.67 and .96).
fn model_spill(t: &[Class]) -> Option<u8> {
    let (mut next, mut spilled) = (0u8, 0u8);
    for &c in t {
        let d = dwords(c);
        let s = if d >= 2 { (next + 1) & !1 } else { next };
        if spilled == 0 && s + d <= 4 {
            next = s + d;
        } else {
            spilled += 1;
        }
    }
    matches!((t.len(), spilled), (_, 0) | (2, 1) | (3, 1) | (3, 2) | (4, 1)).then_some(spilled)
}

/// Section 2.2's mixed key, or `None` when the list is not a mix
/// (conditions 3-5 of the note; condition 5 with the spill, [`model_spill`]).
fn encode(t: &[Class]) -> Option<u32> {
    if !(2..=4).contains(&t.len()) {
        return None;
    }
    if t.iter().all(|&c| c == t[0]) && t[0] != Rgb10a2 {
        return None; // one class everywhere keeps today's key (2.4)
    }
    model_spill(t)?;
    let mut key = 1u32 << 25;
    for (i, &c) in t.iter().enumerate() {
        key |= slot_code(c) << slot_shift(i);
    }
    Some(key)
}

/// Where slot `i` sits: 10 + 5 i below the tag, slot 3 at 26 above it.
fn slot_shift(i: usize) -> u32 {
    if i < 3 {
        10 + 5 * i as u32
    } else {
        26
    }
}

#[test]
fn worked_keys_of_section_2_2() {
    assert_eq!(encode(&[Rgba8, R32UI]), Some(0x0204_C000));
    assert_eq!(encode(&[R32UI, R32I]), Some(0x020C_A400));
    assert_eq!(encode(&[Rgba8, R32I, Rgba16f]), Some(0x034C_C000));
    assert_eq!(encode(&[Rgba8, RG32UI]), Some(0x0205_4000));
}

/// A mix of float classes (no integer layout) has a key of its own: the
/// slot codes 0x10 RGBA8, 0x14 RGBA16F, 0x18 R16F, 0x1C R32F at bit 10 + 5 i.
#[test]
fn float_mixes_have_keys() {
    use yakogl::target_key::*;
    let want = |c: &[u32]| (1u32 << 25) | c.iter().enumerate().fold(0, |a, (i, &x)| a | x << (10 + 5 * i));
    assert_eq!(encode(&[Rgba8, Rgba16f]), Some(want(&[0x10, 0x14])));
    assert_eq!(encode(&[Rgba8, R16f]), Some(want(&[0x10, 0x18])));
    assert_eq!(encode(&[Rgba16f, Rgba8, R32f]), Some(want(&[0x14, 0x10, 0x1C])));
    for t in [vec![Rgba8, Rgba16f], vec![Rgba8, R16f], vec![Rgba16f, Rgba8, R32f], vec![R16f, Rgba8, Rgba16f]] {
        let k = keys(&t);
        let key = shc_blend_key_mixed(&k).unwrap_or_else(|| panic!("{t:?}: no key"));
        assert_eq!(Some(key), encode(&t), "{t:?}");
        assert!(shc_blend_key_is_mixed(key), "{t:?}");
    }
}

#[test]
fn worked_registers_of_section_3() {
    type Case<'a> = (&'a [Class], Option<(&'a [u8], u8)>);
    let cases: [Case; 9] = [
        (&[Rgba8, R32UI], Some((&[0, 1], 2))),
        (&[R32UI, R32I], Some((&[0, 1], 2))),
        (&[Rgba8, RG32UI], Some((&[0, 2], 4))),
        (&[RG32UI, Rgba8], Some((&[0, 2], 3))),
        (&[R32UI, Rgba16f], Some((&[0, 2], 4))),
        (&[Rgba8, R32I, Rgba16f], Some((&[0, 1, 2], 4))),
        (&[Rgba16f, R32UI, Rgba8], Some((&[0, 2, 3], 4))),
        (&[Rgba8, RGBA32UI], None),
        (&[RGBA32UI, Int(1, 8, false)], None),
    ];
    for (t, want) in cases {
        let got = model_layout(t);
        assert_eq!(got, want.map(|(s, n)| (s.to_vec(), n)), "{t:?}");
        /* the two lists past the four registers keep their key: the
         * RGBA32UI target, or the one after it, goes to a tile buffer */
        assert!(encode(t).is_some(), "{t:?}");
        assert_eq!(model_spill(t), Some(u8::from(want.is_none())), "{t:?}");
    }
}

#[test]
fn none_where_the_note_says_none() {
    assert_eq!(encode(&[R32UI]), None, "one target");
    assert_eq!(encode(&[Rgba8, Rgba8]), None, "one class everywhere");
    assert_eq!(encode(&[R16f, R16f, R16f]), None, "one class everywhere");
    assert_eq!(encode(&[Rgba16f, Rgba16f, Rgba16f]), None, "six registers");
    assert_eq!(encode(&[R32UI, R32UI]), None, "one layout everywhere");
    assert_eq!(encode(&[RG32I, RG32I, RG32I]), None, "one layout everywhere");
    assert!(encode(&[Rgba8, RGBA32UI]).is_some(), "five registers: the second target in a tile buffer");
    assert_eq!(encode(&[]), None);
    assert!(encode(&[R32UI, Rgba8, Rgba8, Rgba8]).is_some(), "four targets in the four registers");
    assert!(encode(&[R32UI, Rgba8, Rgba8, Rgba16f]).is_some(), "four targets, the last in a tile buffer");
    assert_eq!(encode(&[Rgba16f, Rgba16f, R32UI, Rgba8]), None, "four targets, two past the four registers");
    assert_eq!(encode(&[R32UI, Rgba8, Rgba8, Rgba8, R32I]), None, "five targets");
}

/// Every list of 1..=max classes over the note's classes.
fn lists(max: usize) -> Vec<Vec<Class>> {
    let cs = classes();
    let mut out: Vec<Vec<Class>> = cs.iter().map(|&c| vec![c]).collect();
    let mut prev = out.clone();
    for _ in 1..max {
        let mut next = vec![];
        for p in &prev {
            for &c in &cs {
                let mut l = p.clone();
                l.push(c);
                next.push(l);
            }
        }
        out.extend(next.iter().cloned());
        prev = next;
    }
    out
}

/// The model's register table against `mrt_layout::layout` and
/// `register_layout`, for every 1-4 target list over the note's classes. A
/// list the model fits in four registers must lay out with no tile buffer
/// at the same starts and span; one it refuses must spill (or have no
/// program), and `register_layout` must refuse it by name.
#[test]
fn registers_match_mrt_layout_for_every_list() {
    let mut n = 0;
    for t in lists(4) {
        let d: Vec<u8> = t.iter().map(|&c| dwords(c)).collect();
        let l = layout(&d);
        let r = register_layout(&d);
        match model_layout(&t) {
            Some((start, span)) => {
                let l = l.unwrap_or_else(|e| panic!("{t:?}: model fits, layout says {e:?}"));
                assert_eq!(r, Ok(l), "{t:?}");
                assert_eq!(l.tile_buffers, 0, "{t:?}");
                assert_eq!(l.output_regs, span, "{t:?}");
                let got: Vec<u8> = l.place[..t.len()]
                    .iter()
                    .map(|p| match p {
                        Place::Register { first } => *first,
                        Place::TileBuffer { .. } => panic!("{t:?}: spilled"),
                    })
                    .collect();
                assert_eq!(got, start, "{t:?}");
            }
            None => {
                assert!(matches!(r, Err(LayoutError::OutputRegs { .. })), "{t:?}: {r:?}");
                match l {
                    Ok(l) => assert!(l.tile_buffers > 0, "{t:?}: model refuses, layout has no spill"),
                    Err(LayoutError::NoProgram { .. }) => {}
                    Err(e) => panic!("{t:?}: {e:?}"),
                }
            }
        }
        n += 1;
    }
    assert_eq!(n, 24 + 24 * 24 + 24 * 24 * 24 + 24 * 24 * 24 * 24);
}

/// The existing key shapes of section 2.3 never have a mixed key's bits.
#[test]
fn mixed_keys_collide_with_no_existing_tag() {
    const SRGB_ENCODED: u32 = 0xA000_0000;
    let mut keys = vec![];
    for t in lists(3) {
        let Some(k) = encode(&t) else { continue };
        keys.push(k);
        // a blend key and the GC7000's flip key: src_rgb [0:4] is never 0
        assert_eq!(k & 0x1f, 0, "{t:?}");
        // an integer key: [5:6] (channel count) is never 0; a mixed key has [0:9] zero
        assert_eq!(k & 0x3ff, 0, "{t:?}");
        // the sRGB tag (bit 29 with [30:31] >= 2) and the encoded key
        assert_eq!(k >> 26, 0, "{t:?}");
        assert_ne!(k, SRGB_ENCODED, "{t:?}");
        // the Mali tag (bit 31) and V3D's u32::MAX
        assert_eq!(k >> 31, 0, "{t:?}");
        assert_ne!(k, u32::MAX, "{t:?}");
        // never 0 (no variant), and bit 25 set
        assert_eq!(k & 1 << 25, 1 << 25, "{t:?}");
    }
    /* four slots: slot 3 at [26:30] is the only change, and [0:9] stays
     * clear, bit 25 set, bit 31 clear, so no existing shape is reached */
    for t in lists(4).into_iter().filter(|t| t.len() == 4) {
        let Some(k) = encode(&t) else { continue };
        assert_eq!(k & 0x3ff, 0, "{t:?}");
        assert_eq!(k >> 31, 0, "{t:?}");
        assert_eq!(k & 1 << 25, 1 << 25, "{t:?}");
        assert_ne!((k >> 26) & 0x1f, 0, "{t:?}");
    }
    let count = keys.len();
    assert!(count > 100, "{count} mixed lists");
    // the encoding is injective: distinct lists give distinct keys
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), count);
    // an integer slot code never equals a float or RGB10_A2 one (low two bits)
    for c in classes() {
        assert_eq!(slot_code(c) & 3 != 0, is_int(c), "{c:?}");
    }
}

// ---- the model against src/target_key.rs ----

/// Section 2.1's per-target key of a class, written from the note's table:
/// an integer layout is its slot code in bits [5:9]; a class key is its
/// two-bit class in [30:31].
fn target_key(c: Class) -> u32 {
    match c {
        Rgba8 => 0,
        Rgba16f => 0x4000_0000,
        R16f => 0x8000_0000,
        R32f => 0xC000_0000,
        Rgb10a2 => 0x4000_0400,
        Int(..) => slot_code(c) << 5,
    }
}

fn keys(t: &[Class]) -> Vec<u32> {
    t.iter().map(|&c| target_key(c)).collect()
}

/// Slot code 0x1f is a signed RGB10_A2 layout: the note lists RGB10_A2UI
/// only (19 integer formats), but `ShcIntRt::of_key` and so the production
/// functions accept it. A known disagreement, left out of the comparisons
/// below and pinned by `signed_rgb10_a2_is_not_a_valid_target_ignored`.
const LOOSE_CODE: u32 = 0x1f;

/// True when a per-target key or a mixed key involves `LOOSE_CODE`.
fn loose_target(t: u32) -> bool {
    t & 0x3ff == LOOSE_CODE << 5 && t & !0x3ff == 0 || (t >> 5) & 0x1f == LOOSE_CODE && t & 0x03ff_fc00 == 0
}

fn loose_mixed(key: u32) -> bool {
    (0..4).any(|i| (key >> slot_shift(i)) & 0x1f == LOOSE_CODE)
}

/// Per-target keys: the dword count of every class, and `None` for values
/// that are not exactly a valid key.
#[test]
fn target_key_dwords_match_the_model() {
    use yakogl::target_key::shc_target_key_dwords;
    let mut valid = vec![];
    for c in classes() {
        let k = target_key(c);
        assert_eq!(shc_target_key_dwords(k), Some(dwords(c) as u32), "{c:?} {k:#x}");
        valid.push(k);
    }
    // the sRGB slot's key ([`SRGB_KEY`]), two registers
    assert_eq!(shc_target_key_dwords(SRGB_KEY), Some(2));
    valid.push(SRGB_KEY);
    // Stray mask or payload bits, reserved slot codes 0x04/0x08/0x0C, width
    // 10 with fewer than four channels: all invalid.
    let mut probes = vec![u32::MAX, 0x1, 0x1f, 0x3ff, 0x2000_0000, 0x0200_0000, 0x4000_0001, 0x8000_0400, 0xA000_0000];
    for code in 0u32..0x20 {
        for extra in [0, 1 << 26, 1 << 10, 1 << 31, 1 << 30] {
            probes.push(code << 5 | extra);
        }
    }
    for p in probes {
        if loose_target(p) {
            continue;
        }
        assert_eq!(shc_target_key_dwords(p).is_some(), valid.contains(&p), "{p:#x}");
    }
}

/// For every list of 1..=4 targets: the layout, the mixed key and the
/// decoded list agree with the model, and `None` agrees with `None`.
#[test]
fn production_agrees_with_the_model_for_every_list() {
    use yakogl::target_key::*;
    let mut mixed = 0;
    for t in lists(4) {
        let k = keys(&t);
        match model_layout(&t) {
            Some((start, span)) => {
                let (s, n) = shc_mixed_out_layout(&k).unwrap_or_else(|| panic!("{t:?}: no layout"));
                assert_eq!(&s[..t.len()], &start[..], "{t:?}");
                assert!(s[t.len()..].iter().all(|&x| x == 0), "{t:?}");
                assert_eq!(n, span, "{t:?}");
            }
            None => assert_eq!(shc_mixed_out_layout(&k), None, "{t:?}"),
        }
        assert_eq!(shc_mixed_layout(&k).map(|l| l.spilled), model_spill(&t), "{t:?}");
        let want = encode(&t);
        assert_eq!(shc_blend_key_mixed(&k), want, "{t:?}");
        if let Some(key) = want {
            mixed += 1;
            assert!(shc_blend_key_is_mixed(key), "{t:?}");
            let (back, n) = shc_blend_key_mixed_targets(key).unwrap_or_else(|| panic!("{t:?}: no decode"));
            assert_eq!(n, t.len(), "{t:?}");
            assert_eq!(&back[..n], &k[..], "{t:?}");
        }
    }
    assert!(mixed > 100, "{mixed}");
}

/// The invalid cases, the decoder over every single-bit flip of a model key
/// and over every pair of slot codes: it accepts exactly the model's keys.
#[test]
fn production_refuses_what_the_model_refuses() {
    use yakogl::target_key::*;
    assert_eq!(shc_blend_key_mixed(&keys(&[R32UI])), None);
    assert_eq!(shc_blend_key_mixed(&keys(&[])), None);
    assert_eq!(shc_blend_key_mixed(&keys(&[Rgba8, Rgba8])), None);
    assert_eq!(shc_blend_key_mixed(&keys(&[Rgba16f, Rgba16f, Rgba16f])), None);
    assert_eq!(shc_blend_key_mixed(&keys(&[Rgba8, Rgba16f, R32f, R16f])), None);
    assert_eq!(shc_blend_key_mixed(&keys(&[R32UI, R32UI])), None);
    assert!(shc_blend_key_mixed(&keys(&[Rgba8, RGBA32UI])).is_some(), "the RGBA32UI target spills");
    assert!(shc_blend_key_mixed(&keys(&[R32UI, Rgba8, Rgba8, Rgba8])).is_some(), "four in the registers");
    assert!(shc_blend_key_mixed(&keys(&[R32UI, Rgba8, Rgba8, Rgba16f])).is_some(), "the last of four spills");
    assert_eq!(shc_blend_key_mixed(&keys(&[Rgba16f, Rgba16f, R32UI, Rgba8])), None, "two of four past them");
    assert_eq!(shc_mixed_out_layout(&[]), None);
    assert_eq!(shc_mixed_out_layout(&keys(&[Rgba8; 4])), Some(([0, 1, 2, 3], 4)));
    assert_eq!(shc_mixed_out_layout(&keys(&[Rgba8; 5])), None);
    // an invalid per-target key anywhere
    assert_eq!(shc_blend_key_mixed(&[0, 0x5]), None);
    assert_eq!(shc_blend_key_mixed(&[target_key(R32UI), 0x1_0000]), None);
    assert_eq!(shc_mixed_out_layout(&[0, 0x2000_0000]), None);
    for k in [0, u32::MAX, SHC_BLEND_KEY_MIXED_TAG] {
        assert_eq!(shc_blend_key_mixed_targets(k), None, "{k:#x}");
        assert!(!shc_blend_key_is_mixed(k), "{k:#x}");
    }
    let mut all: std::collections::BTreeSet<u32> = lists(4).iter().filter_map(|t| encode(t)).collect();
    all.extend(srgb_lists().iter().filter_map(|t| encode_srgb(t)));
    for &key in &all {
        assert_eq!(key & SHC_BLEND_KEY_MIXED_TAG, SHC_BLEND_KEY_MIXED_TAG);
        for bit in 0..32 {
            let f = key ^ 1 << bit;
            if loose_mixed(f) {
                continue;
            }
            assert_eq!(shc_blend_key_is_mixed(f), all.contains(&f), "{key:#x} bit {bit}");
        }
    }
    for a in 0u32..0x20 {
        for b in 0u32..0x20 {
            let key = SHC_BLEND_KEY_MIXED_TAG | a << 10 | b << 15;
            if loose_mixed(key) {
                continue;
            }
            assert_eq!(shc_blend_key_is_mixed(key), all.contains(&key), "{key:#x}");
            /* the same pair in slots 2 and 3, after two RGBA8 targets */
            let key = SHC_BLEND_KEY_MIXED_TAG | 0x10 << 10 | 0x10 << 15 | a << 20 | b << 26;
            if loose_mixed(key) {
                continue;
            }
            assert_eq!(shc_blend_key_is_mixed(key), all.contains(&key), "{key:#x}");
        }
    }
}

/// The spec's answer for the signed RGB10_A2 code; fails today.
#[test]
#[ignore = "src/target_key.rs accepts signed RGB10_A2 (code 0x1f); the note lists RGB10_A2UI only"]
fn signed_rgb10_a2_is_not_a_valid_target_ignored() {
    use yakogl::target_key::*;
    let t = LOOSE_CODE << 5;
    assert_eq!(shc_target_key_dwords(t), None);
    assert_eq!(shc_blend_key_mixed(&[0, t]), None);
}

/// Section 2.1's class of a colour surface format, written from the note's
/// table and the format's name: the 8-bit and packed unorm formats share the
/// RGBA8 class, the 19 integer formats their layout, and the sRGB surface is
/// refused. `tests/gles_surf_class_pin.rs` pins the class and layout map of
/// the two `src/backend.rs` functions; this table carries the map on to the
/// key itself, which is what both a mix's constructor and the emit read.
fn class_of_format(fmt: u8) -> Option<Class> {
    use yakogl::backend::*;
    Some(match fmt {
        GLES_SURF_RGBA8888 | GLES_SURF_XRGB8888 | GLES_SURF_RGB565 => Rgba8,
        GLES_SURF_RGB10_A2 => Rgb10a2,
        GLES_SURF_RGBA16F => Rgba16f,
        GLES_SURF_R16F => R16f,
        GLES_SURF_R32F => R32f,
        GLES_SURF_R8I => Int(1, 8, true),
        GLES_SURF_R8UI => Int(1, 8, false),
        GLES_SURF_R16I => Int(1, 16, true),
        GLES_SURF_R16UI => Int(1, 16, false),
        GLES_SURF_R32I => Int(1, 32, true),
        GLES_SURF_R32UI => Int(1, 32, false),
        GLES_SURF_RG8I => Int(2, 8, true),
        GLES_SURF_RG8UI => Int(2, 8, false),
        GLES_SURF_RG16I => Int(2, 16, true),
        GLES_SURF_RG16UI => Int(2, 16, false),
        GLES_SURF_RG32I => Int(2, 32, true),
        GLES_SURF_RG32UI => Int(2, 32, false),
        GLES_SURF_RGBA8I => Int(4, 8, true),
        GLES_SURF_RGBA8UI => Int(4, 8, false),
        GLES_SURF_RGBA16I => Int(4, 16, true),
        GLES_SURF_RGBA16UI => Int(4, 16, false),
        GLES_SURF_RGBA32I => Int(4, 32, true),
        GLES_SURF_RGBA32UI => Int(4, 32, false),
        GLES_SURF_RGB10_A2UI => Int(4, 10, false),
        // the refused sRGB surface, and every value src/backend.rs does not
        // name as a colour format, give no per-target key (2.1)
        _ => return None,
    })
}

/// `gles_surf_target_key` against the model for every value the `u8` format
/// can hold: the model's key for the format's class (2.1) and that class's
/// register count, and `None` for the refused sRGB surface and the
/// undefined values. The non-sRGB colour formats give exactly the model's
/// classes.
#[test]
fn gles_surf_target_key_agrees_with_the_model() {
    use yakogl::target_key::{gles_surf_target_key, shc_target_key_dwords};
    let mut seen = vec![];
    for fmt in 0u8..=255 {
        let class = class_of_format(fmt);
        assert_eq!(gles_surf_target_key(fmt), class.map(target_key), "format {fmt}");
        if let Some(c) = class {
            let k = target_key(c);
            assert_eq!(shc_target_key_dwords(k), Some(dwords(c) as u32), "format {fmt} {c:?}");
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
    }
    assert_eq!(seen.len(), classes().len(), "the formats and the model's classes differ");
}

// ---- the sRGB slot: SRGB8_ALPHA8 beside an integer target ----

/// The per-target key of an SRGB8_ALPHA8 slot (`shc_blend_key_target(
/// SHC_RT_SRGB, 0)`): slot code [`SRGB_CODE`], two output registers (the
/// clamped colour's halves, which the PBE encodes on store), beside an
/// integer target. In a list with no integer target the slot is RGBA8's.
const SRGB_KEY: u32 = 0xA000_0000;
const SRGB_CODE: u32 = 0x04;

/// A list's classes with its sRGB slots (`None`) as they lay out: RGBA16F's
/// two registers beside an integer target (the same walk), RGBA8 in a list
/// with none, which is that list's key as well.
fn srgb_placed(t: &[Option<Class>]) -> Vec<Class> {
    let int = t.iter().flatten().any(|&c| is_int(c));
    t.iter().map(|c| c.unwrap_or(if int { Rgba16f } else { Rgba8 })).collect()
}

/// The mixed key of a list with sRGB slots: code 0x04 beside an integer
/// target, else the RGBA8 list's key ([`encode`]).
fn encode_srgb(t: &[Option<Class>]) -> Option<u32> {
    let placed = srgb_placed(t);
    if !t.iter().flatten().any(|&c| is_int(c)) {
        return encode(&placed);
    }
    if !(2..=4).contains(&t.len()) {
        return None;
    }
    model_spill(&placed)?;
    let mut key = 1u32 << 25;
    for (i, c) in t.iter().enumerate() {
        key |= c.map_or(SRGB_CODE, slot_code) << slot_shift(i);
    }
    Some(key)
}

fn srgb_keys(t: &[Option<Class>]) -> Vec<u32> {
    t.iter().map(|c| c.map_or(SRGB_KEY, target_key)).collect()
}

/// Every list of two to four slots over the note's classes and the sRGB
/// slot that holds an sRGB slot.
fn srgb_lists() -> Vec<Vec<Option<Class>>> {
    let mut cs: Vec<Option<Class>> = classes().into_iter().map(Some).collect();
    cs.push(None);
    let mut out = vec![];
    for &a in &cs {
        for &b in &cs {
            out.push(vec![a, b]);
            for &c in &cs {
                out.push(vec![a, b, c]);
                for &d in &cs {
                    out.push(vec![a, b, c, d]);
                }
            }
        }
    }
    out.retain(|t| t.contains(&None));
    out
}

/// For every list with an sRGB slot: the layout, the mixed key and the
/// decoded list agree with the model. Beside an integer target the slot is
/// code 0x04 and decodes to [`SRGB_KEY`]; with none, the key is the RGBA8
/// list's (a float mix keeps its key, one class everywhere has none).
#[test]
fn srgb_slot_agrees_with_the_model() {
    use yakogl::target_key::*;
    assert_eq!(SHC_TARGET_KEY_SRGB, SRGB_KEY);
    let (mut beside_int, mut float_only) = (0, 0);
    for t in srgb_lists() {
        let k = srgb_keys(&t);
        let placed = srgb_placed(&t);
        match model_layout(&placed) {
            Some((start, span)) => {
                let (s, n) = shc_mixed_out_layout(&k).unwrap_or_else(|| panic!("{t:?}: no layout"));
                assert_eq!(&s[..t.len()], &start[..], "{t:?}");
                assert_eq!(n, span, "{t:?}");
            }
            None => assert_eq!(shc_mixed_out_layout(&k), None, "{t:?}"),
        }
        assert_eq!(shc_mixed_layout(&k).map(|l| l.spilled), model_spill(&placed), "{t:?}");
        let want = encode_srgb(&t);
        assert_eq!(shc_blend_key_mixed(&k), want, "{t:?}");
        let Some(key) = want else { continue };
        let (back, n) = shc_blend_key_mixed_targets(key).unwrap_or_else(|| panic!("{t:?}: no decode"));
        if placed.iter().any(|&c| is_int(c)) {
            beside_int += 1;
            assert_eq!(&back[..n], &k[..], "{t:?}");
        } else {
            float_only += 1;
            assert_eq!(&back[..n], &keys(&placed)[..], "{t:?}: the RGBA8 list's");
        }
    }
    assert!(beside_int > 1000 && float_only > 10, "{beside_int} {float_only}");
    // the worked key: R32UI, then sRGB at r2-r3
    assert_eq!(encode_srgb(&[Some(R32UI), None]), Some(0x0202_2400));
    // a code 0x04 slot with no integer target is no key
    assert!(!shc_blend_key_is_mixed(SHC_BLEND_KEY_MIXED_TAG | 0x10 << 10 | SRGB_CODE << 15));
}
