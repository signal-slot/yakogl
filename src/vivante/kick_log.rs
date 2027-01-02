// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The kick log (`test-knobs` only): what each submitted kick held, handed
//! to the sink `gc_debug_set_kick_log` sets; no sink by default. The glmark2
//! image's CONFIG_GLMARK2_KICK_SERIES is its user
//! (driver/samples/zephyr/glmark2/src/gm_kick_series.h). It reads what the
//! backend recorded and changes neither the streams nor the kicks.
//!
//! [`opened`] starts a kick's counts, [`recorded`] keeps the addresses of the
//! draw just written, [`drawn`] adds a draw that is in the stream for good,
//! [`submitted`] reports. The counts are kept with no sink
//! too, so that a sink set while a frame is open gets that kick whole.

use super::state::{GcDraw, GcFrame};
use crate::backend::{GlesDraw, GlesTextureBind};
use crate::shaderc::ShcShader;
use crate::util::Global;

/// Entries of `GcKickAddrs`' lists (gc_kick_log.h's GC_KICK_LOG_*).
pub const STREAMS: usize = 4;
pub const VS_TEXTURES: usize = 4;
pub const FS_TEXTURES: usize = 8;

/// `struct gc_kick_addrs` (gc_kick_log.h says what each field is).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcKickAddrs {
    pub depth_gpu: u32,
    pub index_gpu: u32,
    pub num_streams: u32,
    pub num_vs_textures: u32,
    pub num_fs_textures: u32,
    pub stream_gpu: [u32; STREAMS],
    pub vs_texture_gpu: [u32; VS_TEXTURES],
    pub fs_texture_gpu: [u32; FS_TEXTURES],
}

/// `struct gc_kick_log` (gc_kick_log.h says what each field is).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GcKickLog {
    pub fence: i64,
    pub vertices: u64,
    pub kick_id: u32,
    pub slot: u32,
    pub stream_gpu: u32,
    pub stream_bytes: u32,
    pub arena_gpu: u32,
    pub arena_bytes: u32,
    pub targets: u32,
    pub target_gpu: u32,
    pub target_w: u32,
    pub target_h: u32,
    pub draws: u32,
    pub clears: u32,
    pub vs_gpu: u32,
    pub vs_insts: u32,
    pub fs_gpu: u32,
    pub fs_insts: u32,
    pub largest_vertices: u32,
    pub addrs: GcKickAddrs,
}

/* the numbers gc_kick_log.h asserts */
const _: () = {
    assert!(core::mem::size_of::<GcKickLog>() == 168);
    assert!(core::mem::offset_of!(GcKickLog, kick_id) == 16);
    assert!(core::mem::offset_of!(GcKickLog, fs_insts) == 76);
    assert!(core::mem::offset_of!(GcKickLog, addrs) == 84);
};

pub type GcKickLogSink = unsafe extern "C" fn(k: *const GcKickLog);

struct State {
    sink: Option<GcKickLogSink>,
    /// The open kick's counts.
    open: GcKickLog,
    /// The addresses of the draw [`recorded`] last.
    last: GcKickAddrs,
}

static STATE: Global<State> = Global::zeroed();

fn state() -> &'static mut State {
    // SAFETY: single-threaded by contract, like the backend; no caller holds
    // the reference across a call.
    unsafe { STATE.get() }
}

/// Report every kick submitted from here on to `sink`; null for none (the
/// default). The sink runs on the GL thread and must not call GL.
#[no_mangle]
pub extern "C" fn gc_debug_set_kick_log(sink: Option<GcKickLogSink>) {
    state().sink = sink;
}

/// A new stream is open.
pub(super) fn opened() {
    state().open = GcKickLog::default();
}

/// Instructions of a compiled stage: four words each.
fn insts(sh: *const ShcShader) -> u32 {
    // SAFETY: a draw's shader pointers are null or live.
    unsafe { sh.as_ref() }.map_or(0, |s| s.usc_dw / 4)
}

/// The first `N` of `all`, and how many there are.
fn firsts<const N: usize>(all: impl Iterator<Item = u64>) -> ([u32; N], u32) {
    let (mut list, mut n) = ([0; N], 0);
    for gpu in all {
        if let Some(e) = list.get_mut(n as usize) {
            *e = gpu as u32;
        }
        n += 1;
    }
    (list, n)
}

/// The draw `d` was written into the open stream with its depth surface at
/// `depth_gpu`. It may still be taken out again: [`drawn`] says it stays.
pub(super) fn recorded(d: &GcDraw, depth_gpu: u32) {
    /* what texture.rs `emit_slot` binds for an incomplete texture */
    let base = |t: &GlesTextureBind| if t.incomplete != 0 { super::backend::black_texel_gpu() } else { t.base_gpu };
    let streams = &d.streams[..(d.num_streams as usize).min(d.streams.len())];
    let (stream_gpu, num_streams) = firsts(streams.iter().map(|s| s.gpu));
    let (vs_texture_gpu, num_vs_textures) = firsts(d.vs_textures.iter().map(base));
    let (fs_texture_gpu, num_fs_textures) = firsts(d.textures.iter().map(base));
    state().last = GcKickAddrs {
        depth_gpu,
        index_gpu: if d.indexed { d.index_gpu as u32 } else { 0 },
        num_streams,
        num_vs_textures,
        num_fs_textures,
        stream_gpu,
        vs_texture_gpu,
        fs_texture_gpu,
    };
}

/// `gl` is recorded in the open stream and stays there.
pub(super) fn drawn(gl: &GlesDraw) {
    let s = state();
    let k = &mut s.open;
    let target = (gl.target_gpu as u32, gl.target_w, gl.target_h);

    if k.targets == 0 || target != (k.target_gpu, k.target_w, k.target_h) {
        k.targets += 1;
        (k.target_gpu, k.target_w, k.target_h) = target;
    }
    if gl.do_clear || gl.do_clear_depth || gl.do_clear_stencil {
        k.clears += 1;
    }
    if gl.index_count != 0 {
        k.draws += 1;
        let vertices = u64::from(gl.index_count) * u64::from(gl.instance_count.max(1));
        k.vertices += vertices;
        let vertices = u32::try_from(vertices).unwrap_or(u32::MAX);
        if vertices > k.largest_vertices {
            (k.largest_vertices, k.addrs) = (vertices, s.last);
        }
        (k.vs_gpu, k.vs_insts) = (gl.vs_usc_gpu as u32, insts(gl.vs));
        (k.fs_gpu, k.fs_insts) = (gl.fs_usc_gpu as u32, insts(gl.fs));
    }
}

/// The open stream, in frame slot `slot`, was submitted: `f` has its fence
/// and its kick id.
pub(super) fn submitted(slot: usize, f: &GcFrame) {
    let s = state();
    let Some(sink) = s.sink else { return };
    let k = GcKickLog {
        fence: f.fence,
        kick_id: f.kick_id,
        slot: slot as u32,
        stream_gpu: f.cmd.gpu as u32,
        stream_bytes: f.w.used * 4,
        arena_gpu: f.arena.gpu as u32,
        arena_bytes: f.arena_used,
        ..s.open
    };
    // SAFETY: the setter's contract; `k` outlives the call.
    unsafe { sink(&k) }
}
