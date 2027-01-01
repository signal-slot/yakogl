// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The kick log (`gc_debug_set_kick_log`, `test-knobs` only, no sink by
//! default): what each submitted kick holds, handed to a harness's callback
//! from `frame_submit` once the submit has returned its fence. The glmark2
//! image's per-kick lines use it (driver/samples/zephyr/glmark2,
//! `CONFIG_GLMARK2_KICK_SERIES`), joined by fence with the driver's record
//! of the kick's retirement.
//!
//! It only reads what the back end already holds: no command word, no kick
//! boundary and no wait depends on it. The draws are tallied from the moment
//! a stream is opened with a sink set; a stream opened before the sink was
//! set is not reported.
#![cfg(feature = "test-knobs")]

use crate::backend::GlesDraw;
use crate::shaderc::ShcShader;

use super::state::GcFrame;

/// One submitted kick. The C twin is `struct gc_kick_log`
/// (driver/samples/zephyr/glmark2/src/gm_kick_series.h), which asserts the
/// same offsets.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcKickLog {
    /// What the OSAL's submit returned.
    pub fence: i64,
    /// The colour target of the kick's last draw (0: none), `target_w` x
    /// `target_h` pixels.
    pub target_gpu: u64,
    /// The command stream's first word, `stream_bytes` long.
    pub stream_gpu: u64,
    /// The frame arena (client arrays, uniform copies, descriptors), of
    /// which the kick uses the first `arena_bytes`.
    pub arena_gpu: u64,
    /// The code of the last draw with vertices; 0 when the kick has none.
    pub vs_gpu: u64,
    pub fs_gpu: u64,
    pub target_w: u32,
    pub target_h: u32,
    pub kick_id: u32,
    /// Which of the back end's command streams the kick was recorded in.
    pub slot: u32,
    pub stream_bytes: u32,
    pub arena_bytes: u32,
    /// Draws with vertices that were recorded, the mipmap quads included.
    pub draws: u32,
    /// Clears, those of a draw that also has vertices included.
    pub clears: u32,
    /// Runs of draws and clears into one colour target: above 1 the kick
    /// holds several passes and `target_gpu` names only the last.
    pub passes: u32,
    /// Vertices (indices) times instances over `draws`, saturating.
    pub vertices: u32,
    /// Instructions of `vs_gpu` and `fs_gpu`.
    pub vs_instrs: u32,
    pub fs_instrs: u32,
}

const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(size_of::<GcKickLog>() == 96);
    assert!(offset_of!(GcKickLog, target_gpu) == 8);
    assert!(offset_of!(GcKickLog, fs_gpu) == 40);
    assert!(offset_of!(GcKickLog, target_w) == 48);
    assert!(offset_of!(GcKickLog, kick_id) == 56);
    assert!(offset_of!(GcKickLog, draws) == 72);
    assert!(offset_of!(GcKickLog, fs_instrs) == 92);
};

/// The harness's callback; the record lives for the call only.
pub type KickSink = unsafe extern "C" fn(*const GcKickLog);

struct Log {
    sink: Option<KickSink>,
    /// The open stream's draws so far; `None` when it was opened with no
    /// sink set.
    open: Option<GcKickLog>,
}

static mut LOG: Log = Log { sink: None, open: None };

fn log() -> &'static mut Log {
    // SAFETY: single-threaded by contract, as every test knob and the back
    // end's own state; no caller keeps the reference across another call.
    unsafe { &mut *core::ptr::addr_of_mut!(LOG) }
}

/// Report every kick whose stream is opened from now on to `sink`; null
/// (the default) reports nothing. `sink` runs inside the GL call that
/// submitted the kick and must not call GL.
#[no_mangle]
pub extern "C" fn gc_debug_set_kick_log(sink: Option<KickSink>) {
    let l = log();
    l.sink = sink;
    l.open = None;
}

/// `frame_open` started a stream.
pub(super) fn opened() {
    let l = log();
    l.open = l.sink.map(|_| GcKickLog::default());
}

/// # Safety
/// `s` is null or a live compiled shader.
unsafe fn instructions(s: *const ShcShader) -> u32 {
    /* an instruction is four words */
    // SAFETY: the caller's contract.
    unsafe { s.as_ref() }.map_or(0, |s| s.usc_dw / 4)
}

/// `draw_one` recorded `gl` into the open stream. Called only once the draw
/// has succeeded: one that overflowed the stream is taken back out and
/// recorded again in the next, and counts there.
///
/// # Safety
/// `gl`'s shaders are null or live, as `draw_one` needs them.
pub(super) unsafe fn drawn(gl: &GlesDraw) {
    let Some(k) = log().open.as_mut() else {
        return;
    };
    if k.passes == 0 || k.target_gpu != gl.target_gpu {
        k.passes += 1;
    }
    (k.target_gpu, k.target_w, k.target_h) = (gl.target_gpu, gl.target_w, gl.target_h);
    k.clears += u32::from(gl.do_clear || gl.do_clear_depth || gl.do_clear_stencil);
    if gl.index_count == 0 {
        return;
    }
    k.draws += 1;
    k.vertices = k.vertices.saturating_add(gl.index_count.saturating_mul(gl.instance_count.max(1)));
    (k.vs_gpu, k.fs_gpu) = (gl.vs_usc_gpu, gl.fs_usc_gpu);
    // SAFETY: the caller's contract.
    (k.vs_instrs, k.fs_instrs) = unsafe { (instructions(gl.vs), instructions(gl.fs)) };
}

/// `frame_submit` submitted stream `slot`, `f`, whose fence and kick id are set.
pub(super) fn submitted(slot: usize, f: &GcFrame) {
    let l = log();
    let (Some(sink), Some(mut k)) = (l.sink, l.open.take()) else {
        return;
    };
    k.fence = f.fence;
    k.kick_id = f.kick_id;
    k.slot = slot as u32;
    (k.stream_gpu, k.stream_bytes) = (f.cmd.gpu, f.w.used * 4);
    (k.arena_gpu, k.arena_bytes) = (f.arena.gpu, f.arena_used);
    // SAFETY: the harness's callback, with a record that lives for the call.
    unsafe { sink(&k) }
}
