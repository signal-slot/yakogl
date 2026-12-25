// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): W11, the tiled mip chain (`gc_tiled_chain`,
//! `gc_debug_set_tiled_chain`, docs/notes/gc-tiled-wire.md W11; mipmap.rs
//! "tiled chains"), measured on glmark2's terrain through the shared
//! slow-scene harness (`common/gc_scenes.rs`; read `gc_scene_kicks.rs` and
//! `gc_scene_kicks_tiled.rs` for what each count is).
//!
//! Before owned storage covered plain 2D textures, terrain's 800x600 target
//! was rendered into a tiled shadow with `gc_tiled_rt` and `gc_tiled_sample`
//! on, and each of its two chains a frame ended the shadow's span with an RS
//! copy back, which `gc_tiled_chain` made go. Now that target, refract's
//! colour texture and terrain's vertex-stage maps are owned TILED storage
//! (`owned::layout_of`, issue #24, docs/notes/gc-terrain-tiled-copy.md; the
//! harness turns owned storage on): their draws are super-tiled with early
//! depth in place, with no shadow, so there is no tile-in and no copy back
//! for the chain to drop, with any knobs. The table pins one warm frame of
//! terrain, the most over frames 3..=6:
//!
//! ```text
//!                          knobs off   rt+sample+C5   rt+sample+C5+chain   rt+sample+chain
//! RS tile-in               0           0              0                    0
//! RS copy back             0           0              0                    0
//! RS other                 9           9              9                    9
//! ```
//!
//! `gc_tiled_chain` set alone moves nothing (the knob needs the other two).
//! Shadow makes no chain of a shadowed texture, so its stream does not move;
//! refract's does not either. The knob-off and chain-alone runs of both are
//! pinned equal.
//!
//! Every scene runs on linear storage (`gc_scenes::twin_storage`, owned
//! tiled storage off, the back end's default): the knobs measured here act
//! on the GL core's linear textures only, and with owned storage every 2D
//! colour texture these scenes render into is TILED and rendered in place
//! (issue #24, f27479ed9), which leaves them nothing to act on.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_tiled_chain_wire -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use gc_scenes::*;
use std::sync::Mutex;
use yakogl::vivante::backend::{
    gc_debug_set_chain_open_kick, gc_debug_set_tiled_chain, gc_debug_set_tiled_rt, gc_debug_set_tiled_sample,
};

/// Serialises the knobs across this file's tests (process-global).
static KNOB: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug)]
struct Knobs {
    rt: bool,
    sample: bool,
    c5: bool,
    chain: bool,
}

const OFF: Knobs = Knobs { rt: false, sample: false, c5: false, chain: false };

fn set(k: Knobs) {
    gc_debug_set_tiled_rt(i32::from(k.rt));
    gc_debug_set_tiled_sample(i32::from(k.sample));
    gc_debug_set_chain_open_kick(i32::from(k.c5));
    gc_debug_set_tiled_chain(i32::from(k.chain));
}

/// One warm frame of `scene` under `k`: the GC counts and the stream counts,
/// the most over the counted frames, every counted frame the same.
fn frame(k: Knobs, gpu: Gpu, scene: fn() -> Box<dyn FnMut()>) -> (Counts, StreamCounts) {
    let _k = KNOB.lock().unwrap_or_else(|e| e.into_inner());
    set(k);
    let r = std::panic::catch_unwind(|| run_full(gpu, scene, twin_hooks()));
    set(OFF);
    let (frames, _, streams) = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(frames.windows(2).all(|w| w[0] == w[1]), "{k:?}: the counted frames differ: {frames:?}");
    assert!(streams.windows(2).all(|w| w[0] == w[1]), "{k:?}: the counted frames' streams differ: {streams:?}");
    let got = (Counts::max_of(&frames), StreamCounts::max_of(&streams));
    eprintln!("{k:?} {gpu:?}: {:?} {:?}", got.0, got.1);
    got
}

/// `(tile-in, copy back, other)` of a frame's RS kicks.
fn rs(s: &StreamCounts) -> (u32, u32, u32) {
    (s.rs_tile_in, s.rs_copy_back, s.rs_other)
}

/// Knob off: terrain's stream as `gc_scene_kicks_tiled.rs` pins it (no
/// tile-in and no copy back: its maps and target are owned TILED storage; 9
/// fills; 51 draws, the 2 into the target super-tiled with early depth), and
/// `gc_tiled_chain` alone changes nothing (it needs `gc_tiled_rt` and
/// `gc_tiled_sample`).
#[test]
fn terrain_knob_off_is_unchanged() {
    for gpu in [Gpu::Lag, Gpu::Done] {
        let (off_c, off_s) = frame(OFF, gpu, terrain);
        assert_eq!(rs(&off_s), (0, 0, 9), "{gpu:?}: knob-off RS kicks");
        assert_eq!((off_s.draws, off_s.draws_tiled_shadow, off_s.draws_early_z), (51, 2, 2));
        let alone = frame(Knobs { chain: true, ..OFF }, gpu, terrain);
        assert_eq!(alone, (off_c, off_s), "{gpu:?}: gc_tiled_chain alone moved terrain");
    }
}

/// rt+sample+C5 leaves no copy back to drop (terrain's target is owned TILED
/// storage, no shadow), and all four knobs on make no RS job and no CPU work
/// either; the same with C5 off.
#[test]
fn terrain_tiled_chain_has_no_copy_back_to_drop() {
    let base = Knobs { rt: true, sample: true, c5: true, chain: false };
    for gpu in [Gpu::Lag, Gpu::Done] {
        let (_, before) = frame(base, gpu, terrain);
        assert_eq!(rs(&before), (0, 0, 9), "{gpu:?}: rt+sample+C5: RS tile-in, copy back, other");
        let (on_c, on) = frame(Knobs { chain: true, ..base }, gpu, terrain);
        /* nothing makes the storage current on the CPU in a warm frame */
        assert_eq!((on_c.finishes_other, on_c.waits_other, on_c.tiled_copies), (0, 0, 0), "{gpu:?}: {on_c:?}");
        assert_eq!(rs(&on), (0, 0, 9), "{gpu:?}: all four knobs: RS tile-in, copy back, other");
        assert_eq!((on.draws, on.draws_tiled_shadow, on.draws_early_z), (51, 2, 2), "{gpu:?}: draws");
        let (_, no_c5) = frame(Knobs { c5: false, ..Knobs { chain: true, ..base } }, gpu, terrain);
        assert_eq!(rs(&no_c5), (0, 0, 9), "{gpu:?}: rt+sample+chain, C5 off");
    }
}

/// Shadow makes no chain of a shadowed texture: with every knob on its
/// stream is the one of rt+sample+C5, and knob off is what `gc_tiled_chain`
/// alone gives. Refract's 1600x1200 pass draws into its mipmapped colour
/// texture, owned TILED storage, in place (one draw super-tiled with early
/// depth, no shadow), so it has no copy back for the chain to drop and
/// nothing moves; `gc_tiled_chain` alone moves nothing.
#[test]
fn shadow_and_refract_do_not_move() {
    let base = Knobs { rt: true, sample: true, c5: true, chain: false };
    for scene in [shadow as fn() -> Box<dyn FnMut()>, refract] {
        for gpu in [Gpu::Lag, Gpu::Done] {
            assert_eq!(frame(Knobs { chain: true, ..OFF }, gpu, scene), frame(OFF, gpu, scene));
        }
    }
    for gpu in [Gpu::Lag, Gpu::Done] {
        assert_eq!(frame(Knobs { chain: true, ..base }, gpu, shadow), frame(base, gpu, shadow), "{gpu:?}: shadow");
        let (before_c, before) = frame(base, gpu, refract);
        let (on_c, on) = frame(Knobs { chain: true, ..base }, gpu, refract);
        assert_eq!(on_c, before_c, "{gpu:?}: refract's GC counts");
        assert_eq!((rs(&before), rs(&on)), ((0, 0, 4), (0, 0, 4)), "{gpu:?}: refract's RS kicks");
        assert_eq!((on.draws, on.draws_tiled_shadow, on.draws_early_z), (12, 1, 1), "{gpu:?}: refract's draws");
    }
}
