// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): what one warm frame of glmark2's terrain, shadow and
//! refract scenes costs in the Vivante back end with the tiled mip chain
//! (`gc_tiled_chain`, `gc_debug_set_tiled_chain`, docs/notes/gc-tiled-wire.md
//! W11) on, beside the same frame with it off; `gc_tiled_rt` and
//! `gc_tiled_sample` are on in both columns (the chain needs them), and each
//! column is run with C5 (`gc_chain_open_kick`) off and on. The helpers are
//! copied from `gc_scene_kicks_tiled.rs` (which is not edited here); the
//! counts are those of the shared harness (`common/gc_scenes.rs`).
//!
//! Terrain's 2 RS copy backs (the ends of the two tiled colour shadows' spans,
//! `gc_scene_kicks_tiled.rs`) go away with the chain on: the shadow's storage
//! is then sampled in place and no copy back is owed. They stay with the chain
//! off, with C5 off and on alike. So does refract's 1 (its 1600x1200 pass
//! takes a tiled shadow over its depth texture, W12a's shadow arm). Shadow
//! does not move.
//!
//! Every run here has owned storage off (`gc_scenes::linear_targets` in its
//! `after_init`, issue #24): the knobs act on tiled shadows of linear colour
//! targets, which exist only then (the product default until retire-twin).
//! With owned storage on, as `gc_scene_kicks.rs` runs, the scenes' colour 2D
//! textures are the TILED resources themselves and are rendered in place;
//! no shadow is made, so no knob here has anything to change.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_scene_kicks_chain -- --nocapture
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

fn set(chain: bool, c5: bool, on: bool) {
    gc_debug_set_tiled_rt(i32::from(on));
    gc_debug_set_tiled_sample(i32::from(on));
    gc_debug_set_chain_open_kick(i32::from(c5));
    gc_debug_set_tiled_chain(i32::from(chain));
}

/// One warm frame of `scene` with rt+sample on and the given chain and C5
/// settings: the most over the counted frames, all counted frames the same.
/// Every knob is put back to off afterwards.
fn frame(chain: bool, c5: bool, gpu: Gpu, scene: fn() -> Box<dyn FnMut()>) -> (Counts, StreamCounts) {
    let _k = KNOB.lock().unwrap_or_else(|e| e.into_inner());
    set(chain, c5, true);
    let r = std::panic::catch_unwind(|| {
        run_full(gpu, scene, Hooks { after_init: Some(Box::new(linear_targets)), ..Hooks::default() })
    });
    set(false, false, false);
    let (frames, _, streams) = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(frames.windows(2).all(|w| w[0] == w[1]), "the counted frames differ: {frames:?}");
    assert!(streams.windows(2).all(|w| w[0] == w[1]), "the counted frames' streams differ: {streams:?}");
    let got = (Counts::max_of(&frames), StreamCounts::max_of(&streams));
    eprintln!("chain {chain} c5 {c5} {gpu:?}: {:?} {:?}", got.0, got.1);
    got
}

const fn c(kicks: u32, waits_other: u32, waits_swap: u32) -> Counts {
    Counts { kicks, waits_other, finishes_other: 0, tiled_copies: 0, resolves: 0, waits_swap }
}

const fn s(rs_tile_in: u32, rs_copy_back: u32, rs_other: u32, draws: u32, tiled: u32, early_z: u32) -> StreamCounts {
    StreamCounts { rs_tile_in, rs_copy_back, rs_other, draws, draws_tiled_shadow: tiled, draws_early_z: early_z }
}

/// `(chain, c5)` -> expected `(Lag counts, Done counts, stream counts)`.
type Row = (bool, bool, Counts, Counts, StreamCounts);

fn check(name: &str, scene: fn() -> Box<dyn FnMut()>, rows: &[Row]) {
    for &(chain, c5, lag, done, stream) in rows {
        for (gpu, want) in [(Gpu::Lag, lag), (Gpu::Done, done)] {
            let (got, st) = frame(chain, c5, gpu, scene);
            assert_eq!(got, want, "{name} chain {chain} c5 {c5} {gpu:?}: the GC counts");
            assert_eq!(st, stream, "{name} chain {chain} c5 {c5} {gpu:?}: the stream counts");
        }
    }
}

/// terrain: chain off keeps the 2 copy backs (C5 off or on; C5 merges the
/// frame to 1 kick and drops one tile-in); chain on makes them go (2 draws
/// still take a tiled shadow with early depth, 51 draws, 9 fills).
#[test]
fn terrain_chain_off_and_on() {
    let off = c(11, 11, 0);
    let off_done = c(11, 0, 0);
    check(
        "terrain",
        terrain,
        &[
            (false, false, off, off_done, s(3, 2, 9, 51, 2, 2)),
            (false, true, c(1, 0, 1), c(1, 0, 0), s(2, 2, 9, 51, 2, 2)),
            (true, false, off, off_done, s(2, 0, 9, 51, 2, 2)),
            (true, true, c(1, 0, 1), c(1, 0, 0), s(2, 0, 9, 51, 2, 2)),
        ],
    );
}

/// shadow: the chain changes nothing (no chain of a shadowed texture); the
/// depth-only pass is tiled with early depth in every column.
#[test]
fn shadow_chain_off_and_on() {
    let lag = c(2, 0, 1);
    let done = c(2, 0, 0);
    let st = s(0, 0, 3, 3, 1, 1);
    check(
        "shadow",
        shadow,
        &[
            (false, false, lag, done, st),
            (false, true, lag, done, st),
            (true, false, lag, done, st),
            (true, true, lag, done, st),
        ],
    );
}

/// refract: the 1600x1200 pass takes a tiled colour shadow over its
/// super-tiled depth texture (W12a's shadow arm, `ds_cache::
/// shadow_depth_tiled_ok`), 1 draw with early depth; its 1 copy back goes
/// with the chain on, as terrain's do. C5 merges 3 kicks to 2.
#[test]
fn refract_chain_off_and_on() {
    /* the pass's tiled shadow (W12a's shadow arm): its copy back, which the
     * chain makes go */
    let (st, st_chain) = (s(0, 1, 4, 12, 1, 1), s(0, 0, 4, 12, 1, 1));
    let (lag3, done3) = (c(3, 2, 1), c(3, 0, 0));
    let (lag2, done2) = (c(2, 0, 1), c(2, 0, 0));
    check(
        "refract",
        refract,
        &[
            (false, false, lag3, done3, st),
            (false, true, lag2, done2, st),
            (true, false, lag3, done3, st_chain),
            (true, true, lag2, done2, st_chain),
        ],
    );
}
