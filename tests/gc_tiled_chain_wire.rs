// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): W11, the tiled mip chain (`gc_tiled_chain`,
//! `gc_debug_set_tiled_chain`, docs/notes/gc-tiled-wire.md W11; mipmap.rs
//! "tiled chains"), measured on glmark2's terrain through the shared
//! slow-scene harness (`common/gc_scenes.rs`; read `gc_scene_kicks.rs` and
//! `gc_scene_kicks_tiled.rs` for what each count is).
//!
//! With `gc_tiled_rt` and `gc_tiled_sample` on, terrain's 800x600 target is
//! rendered into a tiled shadow and its texture's chain is made twice a
//! frame; each chain ended the shadow's span with an RS copy back (two a
//! frame, terrain-copyback-cause). With `gc_tiled_chain` on as well the
//! chain is drawn into a TILED chain whose level 0 is the shadow, sampled
//! tiled, and the copy backs go; the overlay's tile-in goes too (level 0 of
//! the chain holds the newest pixels). The table pins one warm frame, the
//! most over frames 3..=6:
//!
//! ```text
//!                          knobs off   rt+sample+C5   rt+sample+C5+chain   rt+sample+chain
//! RS tile-in               2           2              2                    2
//! RS copy back             0           2              0                    0
//! RS other                 9           9              9                    9
//! ```
//!
//! The knob-off column is `gc_scene_kicks_tiled.rs`'s (and the same with
//! `gc_tiled_chain` set alone: the knob needs the other two). Shadow makes
//! no chain of a shadowed texture, so its stream does not move. Refract's
//! 1600x1200 pass takes a tiled shadow over its depth texture (W12a's
//! shadow arm), and the chain drops its one copy back. The knob-off and
//! chain-alone runs of both are pinned equal.
//!
//! Every run here has owned storage off (`gc_scenes::linear_targets` in its
//! `after_init`, issue #24): the chain is made over a tiled shadow of a
//! linear colour target, which exists only then (the product default until
//! retire-twin). With owned storage on, as `gc_scene_kicks.rs` runs, the
//! scenes' colour 2D textures are the TILED resources themselves, rendered
//! in place, and their chains are made in that storage; no knob here has a
//! shadow to act on.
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
    let r = std::panic::catch_unwind(|| {
        run_full(gpu, scene, Hooks { after_init: Some(Box::new(linear_targets)), ..Hooks::default() })
    });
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

/// Knob off: terrain's stream as `gc_scene_kicks_tiled.rs` pins it (2
/// tile-ins of the vertex-stage maps, no copy back, 9 fills, 51 draws), and
/// `gc_tiled_chain` alone changes nothing (it needs `gc_tiled_rt` and
/// `gc_tiled_sample`).
#[test]
fn terrain_knob_off_is_unchanged() {
    for gpu in [Gpu::Lag, Gpu::Done] {
        let (off_c, off_s) = frame(OFF, gpu, terrain);
        assert_eq!(rs(&off_s), (2, 0, 9), "{gpu:?}: knob-off RS kicks");
        assert_eq!((off_s.draws, off_s.draws_tiled_shadow, off_s.draws_early_z), (51, 0, 0));
        let alone = frame(Knobs { chain: true, ..OFF }, gpu, terrain);
        assert_eq!(alone, (off_c, off_s), "{gpu:?}: gc_tiled_chain alone moved terrain");
    }
}

/// All four knobs on: the two copy backs that `gc_tiled_rt` and
/// `gc_tiled_sample` (with C5) leave go, and so does nothing else's count
/// but the RS's; the same with C5 off.
#[test]
fn terrain_tiled_chain_drops_the_copy_backs() {
    let base = Knobs { rt: true, sample: true, c5: true, chain: false };
    for gpu in [Gpu::Lag, Gpu::Done] {
        let (_, before) = frame(base, gpu, terrain);
        assert_eq!(rs(&before).1, 2, "{gpu:?}: rt+sample+C5 keeps terrain's two copy backs");
        let (on_c, on) = frame(Knobs { chain: true, ..base }, gpu, terrain);
        /* nothing makes the storage current on the CPU in a warm frame */
        assert_eq!((on_c.finishes_other, on_c.waits_other, on_c.tiled_copies), (0, 0, 0), "{gpu:?}: {on_c:?}");
        assert_eq!(rs(&on), (2, 0, 9), "{gpu:?}: all four knobs: RS tile-in, copy back, other");
        assert_eq!((on.draws, on.draws_tiled_shadow, on.draws_early_z), (51, 2, 2), "{gpu:?}: draws");
        let (_, no_c5) = frame(Knobs { c5: false, ..Knobs { chain: true, ..base } }, gpu, terrain);
        assert_eq!(rs(&no_c5), (2, 0, 9), "{gpu:?}: rt+sample+chain, C5 off");
    }
}

/// Shadow makes no chain of a shadowed texture: with every knob on its
/// stream is the one of rt+sample+C5, and knob off is what `gc_tiled_chain`
/// alone gives. Refract's 1600x1200 pass renders into a tiled shadow of its
/// mipmapped colour texture (W12a's shadow arm: its depth is a depth
/// texture, `ds_cache::shadow_depth_tiled_ok`), so with the chain on its one
/// copy back goes, as terrain's do, and nothing else moves; `gc_tiled_chain`
/// alone moves nothing.
#[test]
fn shadow_does_not_move_and_refract_drops_its_copy_back() {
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
        assert_eq!((rs(&before), rs(&on)), ((0, 1, 4), (0, 0, 4)), "{gpu:?}: refract's RS kicks");
        assert_eq!((on.draws, on.draws_tiled_shadow, on.draws_early_z), (12, 1, 1), "{gpu:?}: refract's draws");
    }
}
