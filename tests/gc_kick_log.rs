// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Vivante back end's kick log (`gc_debug_set_kick_log`,
//! src/vivante/kick_log.rs), what the glmark2 image's per-kick lines
//! (`CONFIG_GLMARK2_KICK_SERIES`) are made of, over glmark2's frames
//! (`common/gc_scenes.rs`):
//!
//! - with no sink, the default, nothing is recorded, also after a sink was
//!   taken away;
//! - with a sink each submitted kick is reported once, under its own id and
//!   fence, and the kicks, waits and streams are those without it;
//! - a draw that overflowed its stream, taken back out and recorded again in
//!   the next, counts once.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_kick_log
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use gc_scenes::{run_full, Counts, Gpu, Hooks, StreamCounts};
use std::sync::Mutex;
use yakogl::gl::consts::GL_TRIANGLES;
use yakogl::vivante::kick_log::{gc_debug_set_kick_log, GcKickLog};

static SEEN: Mutex<Vec<GcKickLog>> = Mutex::new(Vec::new());
/// The sink and the back end are process-global: one test at a time.
static ONE: Mutex<()> = Mutex::new(());

unsafe extern "C" fn sink(k: *const GcKickLog) {
    // SAFETY: the back end's record, live for the call.
    SEEN.lock().unwrap().push(unsafe { *k });
}

type Scene = fn() -> Box<dyn FnMut()>;

/// The scene's frames with the sink set or not: the counts, and what the
/// sink saw.
fn frames(on: bool, scene: Scene) -> (Vec<Counts>, Vec<StreamCounts>, Vec<GcKickLog>) {
    SEEN.lock().unwrap().clear();
    gc_debug_set_kick_log(on.then_some(sink));
    let r = std::panic::catch_unwind(|| run_full(Gpu::Lag, scene, Hooks::default()));
    gc_debug_set_kick_log(None);
    let (counts, _, streams) = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    (counts, streams, std::mem::take(&mut *SEEN.lock().unwrap()))
}

#[test]
fn nothing_is_recorded_without_a_sink_and_the_kicks_are_the_same_with_one() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    for (name, scene) in
        [("terrain", gc_scenes::terrain as Scene), ("shadow", gc_scenes::shadow), ("refract", gc_scenes::refract)]
    {
        let (counts, streams, seen) = frames(false, scene);
        assert!(seen.is_empty(), "{name}: no sink, no record: {seen:?}");
        let (counts_on, streams_on, seen) = frames(true, scene);
        assert_eq!((&counts, &streams), (&counts_on, &streams_on), "{name}: the log changes no kick");
        let kicks = counts.iter().map(|c| c.kicks as usize).sum::<usize>();
        assert!(kicks != 0 && seen.len() >= kicks, "{name}: {} records, {kicks} kicks counted", seen.len());
        for w in seen.windows(2) {
            assert_eq!(w[1].kick_id, w[0].kick_id + 1, "{name}: each kick once, in order");
            assert_eq!(w[1].fence, w[0].fence + 1, "{name}: under its own fence");
            assert_ne!(w[1].slot, w[0].slot, "{name}: streams alternate");
        }
        for k in &seen {
            assert!(k.stream_gpu != 0 && k.stream_bytes != 0 && k.stream_bytes % 8 == 0, "{name}: {k:?}");
            assert!(k.arena_gpu != 0 && k.passes != 0 && k.draws + k.clears != 0, "{name}: {k:?}");
            assert_eq!(k.draws != 0, k.vs_gpu != 0 && k.fs_gpu != 0, "{name}: the code is a draw's: {k:?}");
            assert_eq!(k.draws != 0, k.vs_instrs != 0 && k.fs_instrs != 0, "{name}: {k:?}");
        }
        let (counts, _, seen) = frames(false, scene);
        assert!(seen.is_empty() && counts == counts_on, "{name}: the sink taken away");
    }
}

/// More one-triangle draws in one frame than a command stream holds.
const DRAWS: u32 = 12_000;

fn many_draws() -> Box<dyn FnMut()> {
    let prog = gc_scenes::program(gc_scenes::MODEL_VS, gc_scenes::FLAT_FS, &[]);
    let buf = gc_scenes::model_vbo();
    Box::new(move || {
        for _ in 0..DRAWS {
            gc_scenes::draw(prog, buf, GL_TRIANGLES, 3);
        }
    })
}

#[test]
fn a_draw_recorded_again_in_the_next_stream_counts_once() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (counts, _, seen) = frames(true, many_draws);
    assert!(counts.iter().all(|c| c.kicks >= 2), "the draws overflow a stream: {counts:?}");
    let sum = |f: fn(&GcKickLog) -> u32| seen.iter().map(f).sum::<u32>();
    let all = DRAWS * gc_scenes::FRAMES as u32;
    assert_eq!((sum(|k| k.draws), sum(|k| k.vertices)), (all, 3 * all));
    assert_eq!(sum(|k| k.clears), gc_scenes::FRAMES as u32, "the canvas clear of each frame");
}
