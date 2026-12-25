// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000 (i.MX8MP): what one warm frame of glmark2's terrain, shadow and
//! refract scenes costs in the Vivante back end with the tiled render targets
//! and early depth on (`gc_tiled_rt`, `gc_debug_set_tiled_rt`,
//! docs/notes/gc-tiled-wire.md W4 and W5), beside the same frame with the
//! knob off. The scenes, the stand-in OSAL and the counts are
//! `gc_scene_kicks.rs`'s (the shared harness, `common/gc_scenes.rs`; read
//! that file's header for what each count is); this file adds what the
//! stand-in reads out of each kick's command stream:
//!
//! * RS tile-in: an RS kick from a linear source into a TILED destination
//!   (a tiled shadow's tile-in; the RS copy of a vertex-stage map, the back
//!   end's derived copy, had this shape too until a vertex-sampled 2D texture
//!   was owned, issue #24, and has it in the runs here, which are
//!   `run_full_twin`'s, owned storage off);
//! * RS copy back: an RS kick from a TILED source into a linear destination
//!   (a tiled shadow's resolve at the end of its span);
//! * RS other: fills (`rs_clear.rs`) and linear copies; a TS fill (W8, W9)
//!   is a fill. W9's in-place resolve of a depth TS (`RS_KICKER_INPLACE`) is
//!   in no RS column: the `w8_and_w9_` test counts it (`TsTally::ds_resolves`);
//! * draws that took a tiled target: draw commands issued with
//!   SUPER_TILED in PE_DEPTH_CONFIG (a shadow draw sets it, a draw into an
//!   owned texture's tiles too, and so does a
//!   depth-only pass with a super-tiled depth surface, W12a's no-colour
//!   arm, `backend::depth_only_tiled`);
//! * draws with early depth: draw commands issued with EARLY_Z in
//!   PE_DEPTH_CONFIG.
//!
//! A frame, the most over frames 3..=6, under the depth-sample product
//! default (dtpu mode 4, `DEPTH_TPU_D24X8_FLUSH`: shadow and refract sample
//! their depth texture from the depth surface, no CPU depth resolve; the CPU
//! resolve's counts of mode 0 were 1 wait outside the swap, none in it, and
//! 1 resolve for each) (`Lag`; `Done` differs only in the waits). The tests
//! hold each count at or under these values; the draw columns are the
//! scene's and the knob's, and are exact:
//!
//! ```text
//!                          terrain         shadow          refract
//!                          off     on      off     on      off     on
//! kicks                    11      11      2       2       3       3
//! waits outside the swap   11      11      0       0       2       2      (Lag; 0 in Done)
//! waits in the swap        0       0       1       1       1       1      (Lag; 0 in Done)
//! finish() outside swap    0       0       0       0       0       0
//! CPU tiled copies         0       0       0       0       0       0      (Done: terrain 0)
//! CPU depth resolves       0       0       0       0       0       0
//! RS tile-in               0       0       0       0       0       0
//! RS copy back             0       0       0       0       0       0
//! RS other                 9       9       3       3       4       4
//! draws                    51      51      3       3       12      12
//! draws, tiled target      2       2       0       1       1       1
//! draws, early depth       2       2       0       1       1       1
//! ```
//!
//! A third column per scene, `gc_tiled_rt` on with `gc_tiled_sample` on
//! (W10, `gc_debug_set_tiled_sample`: a single-level shadow sampled straight
//! from the open stream, its copy back left owed; the `on_sample` field): in
//! all three scenes every count equals the knob-on column, so it is not drawn
//! in the table above.
//!
//! Owned storage (`vivante::owned`, on in the harness; issue #24,
//! docs/notes/gc-tiled-storage.md): terrain's 800x600 target and refract's
//! 1600x1200 colour texture are plain 2D RGBA8 textures, so their storage is
//! one TILED resource the pixel engine renders into in place (the
//! tiled-target arm, `owned_rt` in backend.rs) whatever the knobs: the two
//! terrain draws and the one refract draw that took a tiled colour shadow
//! with the knob on take that arm with it off too, with early depth, and no
//! shadow is made, so there is no tile-in and no copy back. Terrain's
//! vertex-stage maps are sampled from their own TILED storage, so their 2
//! RS copies (tile-in shape) are gone as well. The "tiled target" column
//! counts draws with SUPER_TILED in PE_DEPTH_CONFIG, a shadow's or an owned
//! target's alike (the field keeps its name, `draws_tiled_shadow`).
//!
//! What it shows: the knob moves only shadow's depth pass now.
//! Shadow's depth pass (no colour target, a depth texture) takes W12a's
//! no-colour arm: its depth surface super-tiled under SINGLE_BUFFER(2) with
//! early depth, no RS copy, and the window's draws sample that surface in
//! place (dtpu mode 4, `depth_sample::tiled_view_binding`), so still no CPU
//! depth resolve. Refract's 1600x1200 pass has a colour target and a depth
//! texture: W12a's shadow arm (`ds_cache::shadow_depth_tiled_ok` in
//! `tiled_rt_spec`) gives it a tiled colour shadow over a super-tiled depth
//! texture, with early depth and no depth tile status, while that texture is
//! not owned; owned, it takes the tiled-target arm with the knob off too.
//!
//! The knob-off column is `gc_scene_kicks.rs`'s run on the feature set below
//! (no `report-es2`: the harness's depth textures are sized there, see
//! `depth_internalformat`); its bounds are at or under that file's ceilings.
//!
//! Bounds, not exact counts: a change that merges kicks, drops a wait or a
//! fill passes; one that adds any fails. Exact are the draws, and which of
//! them take a tiled target or early depth: that is what the knobs and the
//! owned storage decide.
//!
//! The knob is set before the first context of each run and put back to off
//! after it; [`KNOB`] keeps another test of this file out meanwhile.
//!
//! The runs are the twin's: owned storage is off (`gc_scenes::twin_storage`),
//! as it is by default. With it on a colour 2D texture has no tiled shadow.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_scene_kicks_tiled -- --nocapture
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use gc_scenes::*;
use std::sync::Mutex;
use yakogl::vivante::backend::{gc_debug_set_chain_open_kick, gc_debug_set_tiled_rt, gc_debug_set_tiled_sample};

/* ---- the bounds, off and on ---------------------------------------------------------- */

const fn c(kicks: u32, waits_other: u32, tiled_copies: u32, resolves: u32) -> Counts {
    Counts { kicks, waits_other, finishes_other: 0, tiled_copies, resolves, waits_swap: 0 }
}

/// [`c`] with the swap's own waits: under the depth-sample default (dtpu
/// mode 4) no CPU resolve waits for the depth pass, so the swap does.
const fn cs(kicks: u32, waits_other: u32, tiled_copies: u32, resolves: u32, waits_swap: u32) -> Counts {
    Counts { kicks, waits_other, finishes_other: 0, tiled_copies, resolves, waits_swap }
}

const fn s(
    rs_tile_in: u32,
    rs_copy_back: u32,
    rs_other: u32,
    draws: u32,
    draws_tiled_shadow: u32,
    draws_early_z: u32,
) -> StreamCounts {
    StreamCounts { rs_tile_in, rs_copy_back, rs_other, draws, draws_tiled_shadow, draws_early_z }
}

/// One scene's frame, a GPU model and the knobs (`on`: `gc_tiled_rt`;
/// `sample`: `gc_tiled_sample`, which acts only with `gc_tiled_rt` on): the
/// most over the counted frames, and a check that every counted frame is the
/// same.
fn frame(on: bool, sample: bool, gpu: Gpu, scene: fn() -> Box<dyn FnMut()>) -> (Counts, StreamCounts) {
    frame_chain(on, sample, false, gpu, scene)
}

/// [`frame`] with `gc_chain_open_kick` (C5) set to `chain` as well.
fn frame_chain(
    on: bool,
    sample: bool,
    chain: bool,
    gpu: Gpu,
    scene: fn() -> Box<dyn FnMut()>,
) -> (Counts, StreamCounts) {
    let _k = KNOB.lock().unwrap_or_else(|e| e.into_inner());
    gc_debug_set_tiled_rt(i32::from(on));
    gc_debug_set_tiled_sample(i32::from(sample));
    gc_debug_set_chain_open_kick(i32::from(chain));
    let r = std::panic::catch_unwind(|| run_full_twin(gpu, scene, twin_hooks()));
    gc_debug_set_tiled_rt(0);
    gc_debug_set_tiled_sample(0);
    gc_debug_set_chain_open_kick(0);
    let (frames, _, streams) = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    assert!(frames.windows(2).all(|w| w[0] == w[1]), "the counted frames differ: {frames:?}");
    assert!(streams.windows(2).all(|w| w[0] == w[1]), "the counted frames' streams differ: {streams:?}");
    (Counts::max_of(&frames), StreamCounts::max_of(&streams))
}

/// Serialises the knob across this file's tests (they are threads of one
/// process, and the knob and the back end are process-global).
static KNOB: Mutex<()> = Mutex::new(());

/// The fields of `got` above `max`: every GC count, the swap's waits too.
fn gc_over(got: &Counts, max: &Counts) -> Vec<&'static str> {
    let mut over = got.within(max);
    if got.waits_swap > max.waits_swap {
        over.push("waits in the swap");
    }
    over
}

/// The RS counts of `got` above `max`, and the draw counts that differ from
/// `want`'s.
fn stream_off(got: &StreamCounts, want: &StreamCounts) -> Vec<&'static str> {
    let mut off = Vec::new();
    for (name, g, m) in [
        ("RS tile-in", got.rs_tile_in, want.rs_tile_in),
        ("RS copy back", got.rs_copy_back, want.rs_copy_back),
        ("RS other", got.rs_other, want.rs_other),
    ] {
        if g > m {
            off.push(name);
        }
    }
    for (name, g, w) in [
        ("draws", got.draws, want.draws),
        ("draws, tiled shadow", got.draws_tiled_shadow, want.draws_tiled_shadow),
        ("draws, early depth", got.draws_early_z, want.draws_early_z),
    ] {
        if g != w {
            off.push(name);
        }
    }
    off
}

/// Assert one column: the GC counts and the RS counts at most the bounds,
/// the draw counts exact.
fn hold(what: &str, got: (Counts, StreamCounts), want: (Counts, &StreamCounts)) {
    let over = gc_over(&got.0, &want.0);
    assert!(over.is_empty(), "{what}: {over:?} above {:?}: got {:?}", want.0, got.0);
    let off = stream_off(&got.1, want.1);
    assert!(off.is_empty(), "{what}: {off:?} off {:?}: got {:?}", want.1, got.1);
}

/// A scene with the knob off and on, in both GPU models, each column a bound
/// (`hold`). `(lag, done)` for the GC counts of each model and the stream
/// counts the models share (the GPU model changes waits and the CPU tiled
/// copy, not what a stream holds).
struct Scene {
    name: &'static str,
    run: fn() -> Box<dyn FnMut()>,
    off: (Counts, Counts, StreamCounts),
    on: (Counts, Counts, StreamCounts),
    /// `gc_tiled_rt` and `gc_tiled_sample` both on.
    on_sample: (Counts, Counts, StreamCounts),
    /// `gc_tiled_rt`, `gc_tiled_sample` and `gc_chain_open_kick` (C5) all on.
    all: (Counts, Counts, StreamCounts),
}

/// The all-knobs column, the host prediction X2 session A is compared with.
fn check_all(sc: &Scene) {
    for (gpu, want) in [(Gpu::Lag, sc.all.0), (Gpu::Done, sc.all.1)] {
        let (got, stream) = frame_chain(true, true, true, gpu, sc.run);
        eprintln!("{} all knobs {gpu:?}: {got:?} {stream:?}", sc.name);
        hold(&format!("{} (all knobs, {gpu:?})", sc.name), (got, stream), (want, &sc.all.2));
    }
}

fn check(sc: &Scene) {
    for (knob, sample, gpu_counts) in [(false, false, &sc.off), (true, false, &sc.on), (true, true, &sc.on_sample)] {
        for (gpu, want) in [(Gpu::Lag, gpu_counts.0), (Gpu::Done, gpu_counts.1)] {
            let (got, stream) = frame(knob, sample, gpu, sc.run);
            eprintln!(
                "{} knob {} sample {sample} {gpu:?}: {got:?} {stream:?}",
                sc.name,
                if knob { "on" } else { "off" }
            );
            hold(&format!("{} (knob {knob}, sample {sample}, {gpu:?})", sc.name), (got, stream), (want, &gpu_counts.2));
        }
    }
    check_all(sc);
}

/* ---- the tests ------------------------------------------------------------------------ */

/// terrain. Knob off, `gc_scene_kicks.rs`'s frame: 11 kicks (the canvas clear
/// with the height, normal and terrain passes in one stream, then the chains
/// and passes after them); the RS kicks are 9 fills. The vertex-stage maps
/// are owned TILED storage sampled in place (no RS copy of them), and the
/// 800x600 target is owned too: its 2 depth-tested draws (the terrain pass
/// and the overlay) render into its tiles with early depth (`early_z.rs`:
/// their fragment shaders neither discard nor write depth), no shadow.
/// Knob on: the same, every column (an owned target takes no shadow). No
/// CPU tiled copy and no CPU depth resolve: terrain's depth is a
/// renderbuffer, never sampled.
#[test]
fn terrain_with_gc_tiled_rt_on_beside_off() {
    check(&Scene {
        name: "terrain",
        run: terrain,
        off: (c(11, 11, 0, 0), c(11, 0, 0, 0), s(0, 0, 9, 51, 2, 2)),
        on: (c(11, 11, 0, 0), c(11, 0, 0, 0), s(0, 0, 9, 51, 2, 2)),
        on_sample: (c(11, 11, 0, 0), c(11, 0, 0, 0), s(0, 0, 9, 51, 2, 2)),
        all: (cs(1, 0, 0, 0, 1), cs(1, 0, 0, 0, 0), s(0, 0, 9, 51, 2, 2)),
    });
}

/// shadow. Knob off, `gc_scene_kicks.rs`'s frame: 2 kicks (the canvas clear
/// and the 1600x1200 depth pass in one stream, then the window's ground and
/// lit horse at the swap); under the dtpu default (mode 4)
/// no CPU depth resolve and so no wait outside the swap (the CPU resolve of
/// mode 0 had 1, its `wait_kick`), and the swap's own wait in `Lag`; 3
/// draws, 3 RS fills.
/// Knob on: the depth pass (no colour target, a depth texture) takes W12a's
/// no-colour arm (`backend::depth_only_tiled`): its depth surface is
/// super-tiled and it has early depth, 1 draw in each of those columns. The kicks, waits and RS jobs are knob off's: no shadow, no RS
/// copy, and the window's draws sample the super-tiled surface in place
/// (dtpu mode 4, `depth_sample::tiled_view_binding`), so no CPU depth
/// resolve either. The window's draws stay linear. `gc_tiled_sample` adds
/// nothing (no colour shadow to sample).
#[test]
fn shadow_with_gc_tiled_rt_on_beside_off() {
    check(&Scene {
        name: "shadow",
        run: shadow,
        off: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 0, 0)),
        on: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 1, 1)),
        on_sample: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 1, 1)),
        all: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 1, 1)),
    });
}

/// refract. Knob off, `gc_scene_kicks.rs`'s frame: 3 kicks (the canvas clear
/// with the 1600x1200 pass, the 11-level chain in a stream of its own, the
/// window's bunny at the swap); under the dtpu default
/// (mode 4) no CPU depth resolve, 2 waits outside the swap and the swap's own
/// in `Lag` (mode 0's CPU resolve had 1 outside, its `wait_kick`, and none in
/// the swap); 12 draws, 4 RS fills.
/// The 1600x1200 pass's colour texture (mipmapped RGBA8) is owned TILED
/// storage: its one draw renders into the texture's tiles with early depth,
/// with the knob off as on, and no shadow is made (no tile-in, no copy
/// back). The knobs move nothing. Under dtpu mode 4 the bunny samples the
/// depth texture in place, so no CPU depth resolve. The bunny draws into the
/// window.
#[test]
fn refract_with_gc_tiled_rt_on_beside_off() {
    check(&Scene {
        name: "refract",
        run: refract,
        off: (cs(3, 2, 0, 0, 1), cs(3, 0, 0, 0, 0), s(0, 0, 4, 12, 1, 1)),
        on: (cs(3, 2, 0, 0, 1), cs(3, 0, 0, 0, 0), s(0, 0, 4, 12, 1, 1)),
        on_sample: (cs(3, 2, 0, 0, 1), cs(3, 0, 0, 0, 0), s(0, 0, 4, 12, 1, 1)),
        all: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 4, 12, 1, 1)),
    });
}

/// The depth-only arm of shadow's depth pass (`backend::depth_only_tiled`,
/// `ds_cache::depth_only_tiled_ok`) takes the tiled arm only with the knob on:
/// the same frame has 0 tiled-shadow and 0 early-depth draws with it off and
/// exactly 1 of each on, in every knob combination (the depth pass is the
/// one draw without a colour target; the window's two draws stay linear).
#[test]
fn shadow_depth_only_pass_takes_the_tiled_arm() {
    for gpu in [Gpu::Lag, Gpu::Done] {
        let (_, off) = frame(false, false, gpu, shadow);
        assert_eq!((off.draws_tiled_shadow, off.draws_early_z), (0, 0), "{gpu:?}: knob off");
        for (sample, chain) in [(false, false), (true, false), (true, true)] {
            let (_, on) = frame_chain(true, sample, chain, gpu, shadow);
            assert_eq!(
                (on.draws_tiled_shadow, on.draws_early_z, on.draws),
                (1, 1, 3),
                "{gpu:?}: sample {sample} chain {chain}: the depth-only pass is tiled with early depth"
            );
            assert_eq!((on.rs_tile_in, on.rs_copy_back), (0, 0), "{gpu:?}: no RS copy for a depth-only pass");
        }
    }
}

/* RS byte figures (sa-host-predict's request (b)): only the fills' bytes
 * exist (`TsTally::fill_bytes`, added for W8 below); no column of the copies'
 * bytes is pinned here. */

/* ---- W8 and W9 by scene: none of the three takes a shadow's TS -------------------- */

/// One warm frame's [`TsTally`] of `scene`, `gc_tiled_rt` on or off (the
/// other knobs off), in the `Done` model (the stream is the same in both):
/// every counted frame's tally, which must all be equal.
fn ts_frame(on: bool, scene: fn() -> Box<dyn FnMut()>) -> TsTally {
    use std::cell::RefCell;
    let _k = KNOB.lock().unwrap_or_else(|e| e.into_inner());
    let tallies = RefCell::new(Vec::new());
    let hooks = Hooks {
        after_init: Some(Box::new(|| {
            twin_storage();
            gc_debug_set_tiled_rt(i32::from(on));
        })),
        each_frame: Some(Box::new(|_| tallies.borrow_mut().push(ts_tally()))),
        after_frame: Some(Box::new(|n| {
            let mut t = tallies.borrow_mut();
            let before = t.pop().expect("each_frame's mark");
            t.push(ts_tally().since(&before));
            if n == FRAMES {
                gc_debug_set_tiled_rt(0);
            }
        })),
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_full_twin(Gpu::Done, scene, hooks)));
    gc_debug_set_tiled_rt(0);
    r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    let counted = tallies.into_inner().split_off(FIRST_COUNTED - 1);
    assert!(counted.windows(2).all(|w| w[0] == w[1]), "the counted frames differ: {counted:?}");
    counted[0]
}

/// W8 (the fast colour clear of a shadow's TS) and W9 (the fast depth clear
/// of a shadow draw's super-tiled depth, docs/notes/gc-tiled-wire.md) by
/// scene, measured at this commit (`TsTally`, the stand-in's reading of the
/// streams). Both act on a tiled colour shadow's span. With owned storage
/// (issue #24) terrain's 800x600 target and refract's 1600x1200 colour
/// texture are rendered in place and take no shadow, and shadow's depth
/// pass has no colour target, so no scene has any colour or depth TS work
/// with the knob on or off, and the fills' bytes do not move. W8 and W9
/// themselves are pinned on their own surfaces (tests/gc_ts_fast_clear.rs,
/// tests/gc_tiled_rt.rs, src/vivante/backend_tests_tiled_rt.rs). A change
/// that gives an owned render target a tile status moves this pin.
#[test]
fn w8_and_w9_find_no_shadow_span_in_terrain_shadow_or_refract() {
    for (name, scene) in [("terrain", terrain as fn() -> Box<dyn FnMut()>), ("shadow", shadow), ("refract", refract)] {
        let off = ts_frame(false, scene);
        let on = ts_frame(true, scene);
        eprintln!("{name}: W8/W9 knob off {off:?}, on {on:?}");
        assert_eq!((off.ts_fills, off.ts_resolves, off.ts_draws), (0, 0, 0), "{name}: knob off has no TS work");
        assert_eq!((off.ds_clears, off.ds_resolves, off.ds_draws), (0, 0, 0), "{name}: knob off has no depth TS work");
        assert_eq!(on, off, "{name}: the knob gives no TS work");
    }
}
