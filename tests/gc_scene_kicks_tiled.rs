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
//!   (a tiled shadow's tile-in, and the RS copy of a vertex-stage map,
//!   `tiled_copy.rs`: both are this shape);
//! * RS copy back: an RS kick from a TILED source into a linear destination
//!   (a tiled shadow's resolve at the end of its span);
//! * RS other: fills (`rs_clear.rs`) and linear copies;
//! * draws that took a tiled shadow: draw commands issued with
//!   SUPER_TILED in PE_DEPTH_CONFIG (a shadow draw sets it, and so does a
//!   depth-only pass with a super-tiled depth surface, W12a's no-colour
//!   arm, `backend::depth_only_tiled`);
//! * draws with early depth: draw commands issued with EARLY_Z in
//!   PE_DEPTH_CONFIG.
//!
//! A frame, the most over frames 3..=6, under the depth-sample product
//! default (dtpu mode 4, `DEPTH_TPU_D24X8_FLUSH`: shadow and refract sample
//! their depth texture from the depth surface, no CPU depth resolve; the CPU
//! resolve's counts of mode 0 were 1 wait outside the swap, none in it, and
//! 1 resolve for each) (`Lag`; `Done` differs only in the waits, which the
//! tests pin too):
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
//! RS tile-in               2       3       0       0       0       0
//! RS copy back             0       2       0       0       0       0
//! RS other                 9       9       3       3       4       4
//! draws                    51      51      3       3       12      12
//! draws, tiled shadow      0       2       0       1       0       0
//! draws, early depth       0       2       0       1       0       0
//! ```
//!
//! A third column per scene, `gc_tiled_rt` on with `gc_tiled_sample` on
//! (W10, `gc_debug_set_tiled_sample`: a single-level shadow sampled straight
//! from the open stream, its copy back left owed; the `on_sample` field): in
//! all three scenes every count equals the knob-on column, so it is not drawn
//! in the table above. Terrain keeps its 2 copy backs (why no draw after a
//! terrain shadow takes the `Sampled` path is not traced here); shadow and
//! refract take no colour shadow, so W10 has nothing to sample.
//!
//! What it shows: with the knob on only terrain takes a tiled colour shadow,
//! two draws (which two is the census's to say, tiled-qualify-census:
//! depth-tested draws into a colour target with a renderbuffer depth).
//! Shadow's depth pass (no colour target, a depth texture) takes W12a's
//! no-colour arm: its depth surface super-tiled under SINGLE_BUFFER(2) with
//! early depth, no RS copy, and the window's draws sample that surface in
//! place (dtpu mode 4, `depth_sample::tiled_view_binding`), so still no CPU
//! depth resolve. Refract's 1600x1200 pass has a colour target and a depth
//! texture, which `tiled_rt_spec` refuses (`ds_cache::pe_private`), so its
//! stream is the knob-off one in count. The kicks do not change: a shadow is
//! tiled in and copied back inside the stream that draws into it. Terrain's
//! extra RS kicks are one tile-in and two copy backs.
//!
//! The knob-off column is `gc_scene_kicks.rs`'s run on the feature set below
//! (no `report-es2`: the harness's depth textures are sized there, see
//! `depth_internalformat`). Its counts are at or under that file's ceilings,
//! which are copied here ([`OFF_TERRAIN_LAG`] ...) and asserted; the
//! ceilings stand as they are (terrain 14, shadow 3, refract 4 kicks: the
//! frame merging of gc-frames-ring has since lowered the counts below them),
//! so each test also pins today's knob-off counts exactly.
//!
//! The knob is set before the first context of each run and put back to off
//! after it; [`KNOB`] keeps another test of this file out meanwhile.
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

/* ---- gc_scene_kicks.rs's ceilings, copied: the knob off stays under them ---------------- */

const OFF_TERRAIN_LAG: Counts =
    Counts { kicks: 14, waits_other: 14, finishes_other: 0, tiled_copies: 0, resolves: 0, waits_swap: 0 };
const OFF_TERRAIN_DONE: Counts =
    Counts { kicks: 14, waits_other: 0, finishes_other: 0, tiled_copies: 1, resolves: 0, waits_swap: 0 };
const OFF_SHADOW_LAG: Counts =
    Counts { kicks: 3, waits_other: 1, finishes_other: 0, tiled_copies: 0, resolves: 1, waits_swap: 0 };
const OFF_SHADOW_DONE: Counts =
    Counts { kicks: 3, waits_other: 0, finishes_other: 0, tiled_copies: 0, resolves: 1, waits_swap: 0 };
const OFF_REFRACT_LAG: Counts =
    Counts { kicks: 4, waits_other: 2, finishes_other: 0, tiled_copies: 0, resolves: 1, waits_swap: 0 };
const OFF_REFRACT_DONE: Counts =
    Counts { kicks: 4, waits_other: 0, finishes_other: 0, tiled_copies: 0, resolves: 1, waits_swap: 0 };

/* ---- the counts, off and on ----------------------------------------------------------- */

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
    let r = std::panic::catch_unwind(|| run_full(gpu, scene, Hooks::default()));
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

/// A scene with the knob off and on, in both GPU models: off, under
/// `gc_scene_kicks.rs`'s ceilings and exactly `off`; on, exactly `on`.
/// `(lag, done)` for the GC counts of each model and the stream counts the
/// models share (the GPU model changes waits and the CPU tiled copy, not
/// what a stream holds).
struct Scene {
    name: &'static str,
    run: fn() -> Box<dyn FnMut()>,
    ceilings: (Counts, Counts),
    off: (Counts, Counts, StreamCounts),
    on: (Counts, Counts, StreamCounts),
    /// `gc_tiled_rt` and `gc_tiled_sample` both on (measured at 14e7a7421).
    on_sample: (Counts, Counts, StreamCounts),
    /// `gc_tiled_rt`, `gc_tiled_sample` and `gc_chain_open_kick` (C5) all on.
    all: (Counts, Counts, StreamCounts),
}

/// The all-knobs column, the host prediction X2 session A is compared with.
fn check_all(sc: &Scene) {
    for (gpu, want) in [(Gpu::Lag, sc.all.0), (Gpu::Done, sc.all.1)] {
        let (got, stream) = frame_chain(true, true, true, gpu, sc.run);
        eprintln!("{} all knobs {gpu:?}: {got:?} {stream:?}", sc.name);
        assert_eq!(got, want, "{} (all knobs, {gpu:?}): the GC counts", sc.name);
        assert_eq!(stream, sc.all.2, "{} (all knobs, {gpu:?}): the stream counts", sc.name);
    }
}

fn check(sc: &Scene) {
    for (knob, sample, gpu_counts, ceil) in
        [(false, false, &sc.off, Some(&sc.ceilings)), (true, false, &sc.on, None), (true, true, &sc.on_sample, None)]
    {
        for (gpu, want, ceiling) in
            [(Gpu::Lag, gpu_counts.0, ceil.map(|c| c.0)), (Gpu::Done, gpu_counts.1, ceil.map(|c| c.1))]
        {
            let (got, stream) = frame(knob, sample, gpu, sc.run);
            eprintln!(
                "{} knob {} sample {sample} {gpu:?}: {got:?} {stream:?}",
                sc.name,
                if knob { "on" } else { "off" }
            );
            assert_eq!(got, want, "{} (knob {knob}, sample {sample}, {gpu:?}): the GC counts", sc.name);
            assert_eq!(stream, gpu_counts.2, "{} (knob {knob}, sample {sample}, {gpu:?}): the stream counts", sc.name);
            if let Some(ceiling) = ceiling {
                let over = got.within(&ceiling);
                assert!(
                    over.is_empty(),
                    "{} ({gpu:?}): {over:?} above gc_scene_kicks.rs's ceiling {ceiling:?}",
                    sc.name
                );
            }
        }
    }
    check_all(sc);
}

/* ---- the tests ------------------------------------------------------------------------ */

/// terrain. Knob off, `gc_scene_kicks.rs`'s frame: 11 kicks (the canvas clear
/// with the height, normal and terrain passes in one stream, then the chains
/// and passes after them, gc-frames-ring: under the ceiling of 14); the RS
/// kicks are 2 tiled copies of the vertex-stage maps (tile-in shape) and 9
/// fills; no early depth.
/// Knob on, the same 11 kicks and the same waits (a shadow is tiled in and
/// copied back inside the stream that draws into it): 2 depth-tested draws
/// into a target with a depth renderbuffer take a shadow (both with early
/// depth, `early_z.rs`: their fragment shaders neither discard nor write
/// depth). The RS kicks gain 1 tile-in and 2 copy backs (one at the end of
/// each shadow's span; a span that opens with a whole colour clear tiles
/// nothing in, `backend_tests_tiled_rt.rs`). The fills and the 2
/// copies of the maps are the ones of knob off (terrain's fills went from 11
/// to 9 with 4255adf1, a full pending clear staying on its framebuffer across
/// a bind). No CPU tiled copy and no CPU
/// depth resolve, as off: terrain's depth is a renderbuffer, never sampled.
#[test]
fn terrain_with_gc_tiled_rt_on_beside_off() {
    check(&Scene {
        name: "terrain",
        run: terrain,
        ceilings: (OFF_TERRAIN_LAG, OFF_TERRAIN_DONE),
        off: (c(11, 11, 0, 0), c(11, 0, 0, 0), s(2, 0, 9, 51, 0, 0)),
        on: (c(11, 11, 0, 0), c(11, 0, 0, 0), s(3, 2, 9, 51, 2, 2)),
        on_sample: (c(11, 11, 0, 0), c(11, 0, 0, 0), s(3, 2, 9, 51, 2, 2)),
        all: (cs(1, 0, 0, 0, 1), cs(1, 0, 0, 0, 0), s(2, 2, 9, 51, 2, 2)),
    });
}

/// shadow. Knob off, `gc_scene_kicks.rs`'s frame: 2 kicks (the canvas clear
/// and the 1600x1200 depth pass in one stream, then the window's ground and
/// lit horse at the swap; the ceiling is 3); under the dtpu default (mode 4)
/// no CPU depth resolve and so no wait outside the swap (the CPU resolve of
/// mode 0 had 1, its `wait_kick`), and the swap's own wait in `Lag`; 3
/// draws, 3 RS fills.
/// Knob on: the depth pass (no colour target, a depth texture) takes W12a's
/// no-colour arm (`backend::depth_only_tiled`): its depth surface is
/// super-tiled and it has early depth, 1 draw in each of those columns (0
/// before the arm: the pass took `ds_cache::pe_private`'s refusal and stayed
/// linear). The kicks, waits and RS jobs are knob off's: no shadow, no RS
/// copy, and the window's draws sample the super-tiled surface in place
/// (dtpu mode 4, `depth_sample::tiled_view_binding`), so no CPU depth
/// resolve either. The window's draws stay linear. `gc_tiled_sample` adds
/// nothing (no colour shadow to sample).
#[test]
fn shadow_with_gc_tiled_rt_on_beside_off() {
    check(&Scene {
        name: "shadow",
        run: shadow,
        ceilings: (OFF_SHADOW_LAG, OFF_SHADOW_DONE),
        off: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 0, 0)),
        on: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 1, 1)),
        on_sample: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 1, 1)),
        all: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 3, 3, 1, 1)),
    });
}

/// refract. Knob off, `gc_scene_kicks.rs`'s frame: 3 kicks (the canvas clear
/// with the 1600x1200 pass, the 11-level chain in a stream of its own, the
/// window's bunny at the swap; the ceiling is 4); under the dtpu default
/// (mode 4) no CPU depth resolve, 2 waits outside the swap and the swap's own
/// in `Lag` (mode 0's CPU resolve had 1 outside, its `wait_kick`, and none in
/// the swap); 12 draws, 4 RS fills.
/// Knob on: every count the same and no draw takes a shadow or early depth.
/// The 1600x1200 pass has a colour target with a depth texture, which
/// `tiled_rt_spec` refuses (`ds_cache::pe_private`), and it is not a
/// depth-only pass, so W12a's no-colour arm does not reach it either; the
/// bunny draws into the window.
#[test]
fn refract_with_gc_tiled_rt_on_beside_off() {
    check(&Scene {
        name: "refract",
        run: refract,
        ceilings: (OFF_REFRACT_LAG, OFF_REFRACT_DONE),
        off: (cs(3, 2, 0, 0, 1), cs(3, 0, 0, 0, 0), s(0, 0, 4, 12, 0, 0)),
        on: (cs(3, 2, 0, 0, 1), cs(3, 0, 0, 0, 0), s(0, 0, 4, 12, 0, 0)),
        on_sample: (cs(3, 2, 0, 0, 1), cs(3, 0, 0, 0, 0), s(0, 0, 4, 12, 0, 0)),
        all: (cs(2, 0, 0, 0, 1), cs(2, 0, 0, 0, 0), s(0, 0, 4, 12, 0, 0)),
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

/* RS byte figures (sa-host-predict's request (b)): none exists. The stand-in
 * OSAL reads a kick's stream length (`stream_bytes`) and counts RS jobs by
 * shape, but nothing in `common/gc_scenes.rs` or `tools/hostharness` decodes
 * an RS job's width, height or stride into bytes moved, so no byte column is
 * pinned here and the harness is not changed. */
