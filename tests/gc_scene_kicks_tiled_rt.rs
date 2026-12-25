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
//! What the counts say:
//!
//! * terrain: two draws a frame render into the 800x600 terrain texture
//!   with early depth: the terrain pass and the overlay. The texture is a
//!   plain 2D RGBA8 one, so it is owned TILED storage
//!   (`owned::layout_of`, issue #24, docs/notes/gc-terrain-tiled-copy.md;
//!   the harness turns owned storage on) and both draws are super-tiled in
//!   place whatever the knob: no shadow, so no tile-in, no copy back and no
//!   W8/W9 TS work, and the knob adds nothing. Its depth is a 16-bit
//!   renderbuffer, private to the pixel engine (`ds_cache::pe_private`).
//! * shadow: its depth pass has no colour target and writes a depth
//!   texture, so it takes W12a's no-colour arm (`backend::depth_only_tiled`,
//!   `ds_cache::depth_only_tiled_ok`): a super-tiled depth surface with
//!   early depth, sampled in place by the window's draws (depth_sample.rs
//!   `tiled_view_binding`). One early-depth draw a frame more; no RS job,
//!   kick or wait, since there is no colour shadow to tile in or copy back.
//!   A depth texture is GL_R32F storage, which stays the GL core's linear
//!   chain, so this is still the knob's.
//! * refract: its 1600x1200 distance pass has a colour texture and a depth
//!   texture, which the next pass samples. The colour texture is owned
//!   TILED storage, so its one draw is super-tiled with early depth whatever
//!   the knob, with no shadow and no copy back; the knob adds nothing. The
//!   window's draws do not qualify.
//!
//! A change that makes another draw qualify, or one stop, fails here and
//! moves the pins in the same commit, with the note's account.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,report-es2,test-knobs --test gc_scene_kicks_tiled_rt -- --nocapture
//! ```
//!
//! Every scene runs on linear storage (`gc_scenes::twin_storage`, owned
//! tiled storage off, the back end's default): the knobs measured here act
//! on the GL core's linear textures only, and with owned storage every 2D
//! colour texture these scenes render into is TILED and rendered in place
//! (issue #24, f27479ed9), which leaves them nothing to act on.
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
            twin_storage();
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

/// Run `scene` off and on under both models: the counts are the same, every
/// counted frame with the knob off has `off_early_z` early-depth draws (the
/// draws into an owned TILED texture, which are super-tiled with early depth
/// whatever the knob), and every counted frame's tally with the knob on is
/// the one off plus `added`.
fn check(name: &str, scene: Scene, off_early_z: u32, added: StreamTally) {
    for gpu in [Gpu::Lag, Gpu::Done] {
        let (counts_off, tally_off) = run_knob(gpu, false, scene);
        let (counts_on, tally_on) = run_knob(gpu, true, scene);
        eprintln!("{name} {gpu:?}: off {:?} {:?}", counts_off.last(), tally_off.last());
        eprintln!("{name} {gpu:?}: on  {:?} {:?}", counts_on.last(), tally_on.last());
        assert_eq!(counts_on, counts_off, "{name} ({gpu:?}): the knob changed the frame's counts");
        assert_eq!(tally_off.len(), FRAMES + 1 - FIRST_COUNTED);
        for (n, (off, on)) in tally_off.iter().zip(&tally_on).enumerate() {
            let frame = FIRST_COUNTED + n;
            assert_eq!(
                off.early_z_draws, off_early_z,
                "{name} ({gpu:?}) frame {frame}: early depth with the knob off: {off:?}"
            );
            assert_eq!(on.draws, off.draws, "{name} ({gpu:?}) frame {frame}: the knob changed the draws");
            assert_eq!(on.since(off), added, "{name} ({gpu:?}) frame {frame}: off {off:?}, on {on:?}");
        }
    }
}

/// terrain: the terrain pass and the overlay draw into the 800x600 terrain
/// texture, a plain 2D RGBA8 texture and so owned TILED storage
/// (`owned::layout_of`, docs/notes/gc-terrain-tiled-copy.md): the two draws
/// are super-tiled with early depth in place with the knob off as well, and
/// no shadow is made, so the knob adds no RS job (no tile-in, no copy back,
/// no W8 or W9 TS fill) and no early-depth draw.
#[test]
fn terrain_draws_into_its_owned_target_tiled_with_or_without_the_knob() {
    check("terrain", terrain, 2, StreamTally::default());
}

/// shadow: the depth-only pass writes a super-tiled depth texture with
/// early depth (W12a's no-colour arm); no RS job and no kick more.
#[test]
fn shadow_with_the_knob_takes_early_depth_in_its_depth_pass() {
    let added = StreamTally { early_z_draws: 1, ..StreamTally::default() };
    check("shadow", shadow, 0, added);
}

/// refract: the 1600x1200 distance pass draws into a colour texture that is
/// owned TILED storage (a plain 2D RGBA8 texture, `owned::layout_of`) over a
/// depth texture: its one draw is super-tiled with early depth with the knob
/// off as well, and no shadow is made, so the knob adds no RS job (no copy
/// back, no W8 TS fill) and no early-depth draw. No kick more.
#[test]
fn refract_draws_into_its_owned_target_tiled_with_or_without_the_knob() {
    check("refract", refract, 1, StreamTally::default());
}
