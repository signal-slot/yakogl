// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GC7000: the kick log (`gc_debug_set_kick_log`, src/vivante/kick_log.rs)
//! over the scene harness: one report a submitted kick, in order, with its
//! own draws; a draw that did not fit its stream and was recorded again in
//! the next kick counts once; the addresses are the largest draw's, each list
//! with its whole count; no report without a sink; and the same kicks
//! and streams with a sink as without.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_kick_log
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use gc_scenes::{program, quad_vbo, run_full, snapshot, terrain, Counts, Gpu, Hooks, StreamCounts, FLAT_FS, QUAD_VS};
use std::sync::Mutex;
use yakogl::gl::buffer::{glBindBuffer, glBufferData, glGenBuffers};
use yakogl::gl::consts::*;
use yakogl::gl::draw::glDrawElements;
use yakogl::gl::program::glUseProgram;
use yakogl::gl::vertex::{glDisableVertexAttribArray, glEnableVertexAttribArray, glVertexAttribPointer};
use yakogl::vivante::kick_log::{gc_debug_set_kick_log, GcKickLog};

/// The sink is process-global and the tests are threads of one process.
static SINK: Mutex<()> = Mutex::new(());
static GOT: Mutex<Vec<GcKickLog>> = Mutex::new(Vec::new());

unsafe extern "C" fn sink(k: *const GcKickLog) {
    // SAFETY: the back end passes a live record.
    GOT.lock().unwrap().push(unsafe { *k });
}

type Frames = (Vec<Counts>, Vec<StreamCounts>);

/// Run `scene`, with the sink set after its first frame or not at all: the
/// counted frames, the reports, and the kicks submitted since the sink was
/// (or would have been) set.
fn run(scene: fn() -> Box<dyn FnMut()>, log: bool) -> (Frames, Vec<GcKickLog>, u32) {
    let _s = SINK.lock().unwrap_or_else(|e| e.into_inner());
    GOT.lock().unwrap().clear();
    let (mut from, mut to) = (0, 0);
    let hooks = Hooks {
        after_frame: Some(Box::new(|n| {
            if n == 1 {
                from = snapshot().kicks;
                gc_debug_set_kick_log(log.then_some(sink));
            }
            to = snapshot().kicks;
        })),
        ..Hooks::default()
    };
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_full(Gpu::Lag, scene, hooks)));
    gc_debug_set_kick_log(None);
    let (counts, _, streams) = r.unwrap_or_else(|e| std::panic::resume_unwind(e));
    let got = std::mem::take(&mut *GOT.lock().unwrap());
    ((counts, streams), got, to - from)
}

#[test]
fn terrain_reports_each_kick_and_submits_the_same() {
    let (with, got, kicks) = run(terrain, true);
    let (without, none, _) = run(terrain, false);
    assert!(none.is_empty(), "no sink, no report");
    assert_eq!(with, without, "the log changes no kick and no stream");
    assert_eq!(got.len(), kicks as usize, "one report a kick");
    for w in got.windows(2) {
        assert_eq!(w[1].kick_id, w[0].kick_id + 1);
        assert!(w[1].fence > w[0].fence);
        assert_eq!(w[1].slot, (w[0].slot + 1) % 4, "the back end's four frame slots in turn");
    }
    for k in &got {
        assert!(k.stream_gpu != 0 && k.stream_bytes != 0 && k.stream_bytes % 8 == 0, "{k:?}");
        assert!(k.arena_gpu != 0 && k.arena_gpu != k.stream_gpu, "{k:?}");
        assert!(k.draws != 0 && k.vertices >= 3 * u64::from(k.draws), "{k:?}");
        assert!(k.targets != 0 && k.target_gpu != 0 && k.target_w != 0 && k.target_h != 0, "{k:?}");
        assert!(k.vs_gpu != 0 && k.vs_insts != 0 && k.fs_gpu != 0 && k.fs_insts != 0, "{k:?}");
    }
    for (i, a) in got.iter().enumerate() {
        for b in &got[i + 1..] {
            assert_eq!(a.slot == b.slot, a.stream_gpu == b.stream_gpu, "a slot is one stream buffer");
        }
    }
}

/// Quads a frame, enough to fill a command stream more than once.
const QUADS: u32 = 20_000;

fn many_quads() -> Box<dyn FnMut()> {
    let (prog, quad) = (program(QUAD_VS, FLAT_FS, &[]), quad_vbo());
    Box::new(move || {
        for _ in 0..QUADS {
            gc_scenes::draw(prog, quad, GL_TRIANGLE_STRIP, 4);
        }
    })
}

#[test]
fn a_draw_recorded_again_in_the_next_kick_counts_once() {
    let ((counts, _), got, kicks) = run(many_quads, true);
    assert!(counts.iter().all(|c| c.kicks > 1), "the frames overflow their stream: {counts:?}");
    assert_eq!(got.len(), kicks as usize);
    /* frames from the second on, each ended by the swap's kick: the frame's
     * draws add up, over its kicks, to the quads drawn */
    let (mut draws, mut vertices, mut clears, mut frames) = (0, 0, 0, 0);
    for k in &got {
        draws += k.draws;
        vertices += k.vertices;
        clears += k.clears;
        if draws >= QUADS {
            assert_eq!((draws, vertices, clears), (QUADS, u64::from(QUADS) * 4, 1));
            (draws, vertices, clears) = (0, 0, 0);
            frames += 1;
        }
    }
    assert_eq!(draws, 0, "the last frame is whole");
    assert!(frames >= counts.len());
}

/// A quad, an indexed draw of 96 vertices from five buffers with nine
/// textures, and a quad again, in one kick.
fn largest_in_the_middle() -> Box<dyn FnMut()> {
    const VS: &str = "attribute vec2 a0;\nattribute vec2 a1;\nattribute vec2 a2;\nattribute vec2 a3;\n\
        attribute vec2 a4;\nvarying vec2 v;\n\
        void main() { v = a1 + a2; gl_Position = vec4(a0 + a3 * a4, 0.0, 1.0); }\n";
    let names: Vec<String> = (0..9).map(|i| format!("t{i}")).collect();
    let decl: String = names.iter().map(|n| format!("uniform sampler2D {n};\n")).collect();
    let sum: Vec<String> = names.iter().map(|n| format!("texture2D({n}, v)")).collect();
    let fs = format!(
        "precision mediump float;\n{decl}varying vec2 v;\nvoid main() {{ gl_FragColor = {}; }}\n",
        sum.join(" + ")
    );
    let samplers: Vec<(&str, i32)> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i as i32)).collect();
    let (big, small, quad) = (program(VS, &fs, &samplers), program(QUAD_VS, FLAT_FS, &[]), quad_vbo());
    let vbos: Vec<u32> = (0..5).map(|_| gc_scenes::model_vbo()).collect();
    let textures: Vec<u32> = (0..9).map(|_| gc_scenes::image(16, 16, false)).collect();
    let indices: Vec<u16> = (0..96).collect();
    let mut ib = 0;
    // SAFETY: plain GL calls; `indices` lives across glBufferData.
    unsafe {
        glGenBuffers(1, &mut ib);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
        glBufferData(GL_ELEMENT_ARRAY_BUFFER, 192, indices.as_ptr().cast(), GL_STATIC_DRAW);
        glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
    }
    Box::new(move || {
        gc_scenes::draw(small, quad, GL_TRIANGLE_STRIP, 4);
        for (i, &t) in textures.iter().enumerate() {
            gc_scenes::bind(GL_TEXTURE0 + i as u32, t);
        }
        // SAFETY: plain GL calls; the attributes and the indices read buffers.
        unsafe {
            glUseProgram(big);
            for (i, &b) in vbos.iter().enumerate() {
                glBindBuffer(GL_ARRAY_BUFFER, b);
                glEnableVertexAttribArray(i as u32);
                glVertexAttribPointer(i as u32, 2, GL_FLOAT, 0, 0, core::ptr::null());
            }
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, ib);
            glDrawElements(GL_TRIANGLES, 96, GL_UNSIGNED_SHORT, core::ptr::null());
            glBindBuffer(GL_ELEMENT_ARRAY_BUFFER, 0);
            (0..5).for_each(|i| glDisableVertexAttribArray(i));
        }
        gc_scenes::draw(small, quad, GL_TRIANGLE_STRIP, 4);
    })
}

#[test]
fn the_addresses_are_the_largest_draws_and_a_count_tells_what_is_left_out() {
    let (_, got, _) = run(largest_in_the_middle, true);
    assert!(!got.is_empty());
    let distinct = |l: &[u32]| l.iter().filter(|g| **g != 0).collect::<std::collections::BTreeSet<_>>().len();
    for k in &got {
        let a = &k.addrs;
        assert_eq!((k.draws, k.vertices, k.largest_vertices), (3, 104, 96), "{k:?}");
        assert_eq!((a.num_streams, a.num_vs_textures, a.num_fs_textures), (5, 0, 9), "{k:?}");
        assert_eq!((distinct(&a.stream_gpu), distinct(&a.fs_texture_gpu)), (4, 8), "{k:?}");
        assert!(a.index_gpu != 0 && a.vs_texture_gpu == [0; 4], "{k:?}");
        assert_eq!(a, &got[0].addrs, "static buffers and textures stay where they are");
    }
}
