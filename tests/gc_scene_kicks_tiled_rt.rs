// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): what the tiled render targets and early depth
//! (`gc_tiled_rt`, docs/notes/gc-tiled-wire.md W4 and W5, plan #355) change
//! in a warm frame of glmark2's terrain, shadow and refract, on the harness
//! of `gc_scene_kicks.rs` (`tests/common/gc_scenes.rs`). Each scene runs
//! with the knob off and then on, under both GPU models, and the test pins:
//!
//! * the counts of `gc_scene_kicks.rs` (kicks, waits outside the swap,
//!   `finish()` calls, CPU tiled copies, CPU depth resolves) are the same
//!   with the knob on: the tile-in and the copy back are RS jobs in the
//!   stream being recorded, never a kick, a wait or a CPU copy of their own;
//! * the RS jobs and early-depth draws the knob adds to the submitted
//!   streams ([`StreamTally`]), frame by frame.
//!
//! What the counts say (2026-11-14, main at dfce5988):
//!
//! * terrain: two draws a frame render into the tiled shadow of the
//!   800x600 terrain target and take early depth: the terrain pass (it opens
//!   with a whole colour clear, so no tile-in) and the overlay (blended into
//!   the same target in a later pass: one RS tile-in). Each pass ends with
//!   its copy back before the mipmap chain reads the target: 2 copies back
//!   and 1 tile-in, 3 RS jobs a frame more. Its depth is a 16-bit
//!   renderbuffer, private to the pixel engine (`ds_cache::pe_private`).
//! * shadow: its depth pass has no colour target and writes a depth
//!   texture, so it takes W12a's no-colour arm (`backend::depth_only_tiled`,
//!   `ds_cache::depth_only_tiled_ok`): a super-tiled depth surface with
//!   early depth, sampled in place by the window's draws (depth_sample.rs
//!   `tiled_view_binding`). One early-depth draw a frame more; no RS job,
//!   kick or wait, since there is no colour shadow to tile in or copy back.
//! * refract: its 1600x1200 distance pass has a colour target and a depth
//!   *texture*, which the next pass samples. It is not private to the pixel
//!   engine, but W12a's shadow arm (`ds_cache::shadow_depth_tiled_ok` in
//!   `backend.rs` `tiled_rt_spec`) lets a depth texture lie super-tiled
//!   under a tiled colour shadow: one draw a frame into the shadow with
//!   early depth, one copy back, no kick or wait more. The window's draws do
//!   not qualify.
//!
//! A change that makes another draw qualify, or one stop, fails here and
//! moves the pins in the same commit, with the note's account.
//!
//! Every run here has owned storage off (`gc_scenes::linear_targets` in its
//! `after_init`, issue #24): the knobs act on tiled shadows of linear colour
//! targets, which exist only then (the product default until retire-twin).
//! With owned storage on, as `gc_scene_kicks.rs` runs, the scenes' colour 2D
//! textures are the TILED resources themselves and are rendered in place;
//! no shadow is made, so no knob here has anything to change.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2,test-knobs --test gc_scene_kicks_tiled_rt -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs,report-es2 every-declared

#![cfg(all(
    feature = "host-test",
    feature = "gpu-vivante",
    feature = "shaderc-online",
    feature = "report-es2",
    feature = "test-knobs"
))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use gc_scenes::*;
use std::cell::RefCell;
use yakogl::vivante::backend::gc_debug_set_tiled_rt;

type Scene = fn() -> Box<dyn FnMut()>;

/// `scene` under `gpu` with the knob set to `on` from `gc_init` on: the
/// counts of frames FIRST_COUNTED..=FRAMES, and the stream tally of each.
/// The knob is only ever written inside `run_with`'s hooks, where the
/// harness's `SERIAL` lock is held: the tests of this file run on parallel
/// threads under libtest, and a write after `run_with` returned would race
/// the next test's run (the knob is a plain static, single-threaded by
/// contract). Every run sets it in `after_init`, so a run that panicked with
/// it on leaves nothing to the next; a run that ends sets it off.
fn run_knob(gpu: Gpu, on: bool, scene: Scene) -> (Vec<Counts>, Vec<StreamTally>) {
    let tallies = RefCell::new(Vec::new());
    let hooks = Hooks {
        after_init: Some(Box::new(|| {
            linear_targets();
            gc_debug_set_tiled_rt(i32::from(on));
        })),
        each_frame: Some(Box::new(|_| tallies.borrow_mut().push(stream_tally()))),
        after_frame: Some(Box::new(|n| {
            let mut t = tallies.borrow_mut();
            let before = t.pop().expect("each_frame's mark");
            t.push(stream_tally().since(&before));
            if n == FRAMES {
                gc_debug_set_tiled_rt(0);
            }
        })),
    };
    let (counts, _) = run_with(gpu, scene, hooks);
    (counts, tallies.into_inner().split_off(FIRST_COUNTED - 1))
}

/// Run `scene` off and on under both models: the counts are the same, and
/// every counted frame's tally with the knob on is the one off plus `added`.
fn check(name: &str, scene: Scene, added: StreamTally) {
    for gpu in [Gpu::Lag, Gpu::Done] {
        let (counts_off, tally_off) = run_knob(gpu, false, scene);
        let (counts_on, tally_on) = run_knob(gpu, true, scene);
        eprintln!("{name} {gpu:?}: off {:?} {:?}", counts_off.last(), tally_off.last());
        eprintln!("{name} {gpu:?}: on  {:?} {:?}", counts_on.last(), tally_on.last());
        assert_eq!(counts_on, counts_off, "{name} ({gpu:?}): the knob changed the frame's counts");
        assert_eq!(tally_off.len(), FRAMES + 1 - FIRST_COUNTED);
        for (n, (off, on)) in tally_off.iter().zip(&tally_on).enumerate() {
            let frame = FIRST_COUNTED + n;
            assert_eq!(off.early_z_draws, 0, "{name} ({gpu:?}) frame {frame}: early depth with the knob off: {off:?}");
            assert_eq!(on.draws, off.draws, "{name} ({gpu:?}) frame {frame}: the knob changed the draws");
            assert_eq!(on.since(off), added, "{name} ({gpu:?}) frame {frame}: off {off:?}, on {on:?}");
        }
    }
}

/// terrain: the terrain pass and the overlay render into the shadow with
/// early depth; 2 copies back, 1 tile-in (the overlay's). The terrain pass's
/// whole colour clear is W8's fast clear of the shadow's colour TS: the RS
/// fill that was the shadow's colour fill (counted with the knob off as
/// well) now fills the TS buffer, a TILED destination, so the knob adds one
/// more RS job into a tiled destination but no RS job. Its depth clear is
/// W9's fast clear of the super-tiled depth surface's TS: the same, one more
/// into a tiled destination and no RS job; the in-place resolve that ends
/// the stream is an `RS_KICKER_INPLACE`, which `rs_kicks` does not count
/// (gc_scene_kicks_tiled.rs `w9_` counts it).
#[test]
fn terrain_with_the_knob_takes_two_shadow_draws_and_no_kick_more() {
    let added = StreamTally { rs_kicks: 3, rs_from_tiled: 2, rs_to_tiled: 3, draws: 0, early_z_draws: 2 };
    check("terrain", terrain, added);
}

/// shadow: the depth-only pass writes a super-tiled depth texture with
/// early depth (W12a's no-colour arm); no RS job and no kick more.
#[test]
fn shadow_with_the_knob_takes_early_depth_in_its_depth_pass() {
    let added = StreamTally { early_z_draws: 1, ..StreamTally::default() };
    check("shadow", shadow, added);
}

/// refract: the 1600x1200 distance pass has a colour texture and a depth
/// texture; W12a's shadow arm (`ds_cache::shadow_depth_tiled_ok`) gives it
/// a tiled colour shadow over a super-tiled depth texture with early depth,
/// and no depth TS. Its whole colour clear is W8's fast clear of the
/// shadow's TS (the colour fill becomes a TS fill, a TILED destination: one
/// more into a tiled destination, no RS job), and the span ends with one
/// copy back (one RS job more, from a tiled source). No kick more.
#[test]
fn refract_with_the_knob_takes_one_shadow_draw_and_no_kick_more() {
    let added = StreamTally { rs_kicks: 1, rs_from_tiled: 1, rs_to_tiled: 1, draws: 0, early_z_draws: 1 };
    check("refract", refract, added);
}
