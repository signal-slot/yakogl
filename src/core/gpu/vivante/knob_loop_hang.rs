// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The `[loop]` hang knob: one change to the draw stream at a time, for board
//! runs that look for the cause of the GPU hang in glmark2's `[loop]` scenes on
//! the i.MX 8M Nano and the i.MX8MP (issue #36745).
//!
//! | mode | the stream |
//! |---|---|
//! | [`STREAM`] (0, the default) and every unknown value | as without the knob |
//! | [`HALF_VERTICES`] (1) | the low 8 bits of `VS_LOAD_BALANCING` halved, the rest kept: fewer vertices in flight |
//! | [`FRAME_END_STALL`] (2) | one more FE to PE semaphore and stall at the end of every submitted stream |
//! | [`NO_PREFETCH`] (3) | no `VS_ICACHE_PREFETCH` and no `PS_ICACHE_PREFETCH` write |
//!
//! The load-balancing word is in the shader state group, which the open
//! stream keeps while its key is unchanged; the key holds [`half_vertices`]
//! (`vivante::backend`'s `shader_key`), so the next draw after a switch
//! writes the new word. The prefetches and the closing stall are in no group:
//! they follow the mode at each draw and at each submit.
//!
//! That word has hung a board before, with values the formula does not give
//! (docs/notes/gc-vs-load-balancing.md, section 2): mode 1 is for a board
//! that can be power-cycled.
//!
//! How a board session selects it: the C setter
//! `gc_debug_set_loop_hang(mode)` (returns the previous mode) exists only in
//! a library built with the crate's `test-knobs` feature; the glmark2
//! sample's `GLMARK2_GC_LOOP_HANG_MODE_<n>` options call it. Without the
//! feature [`mode`] is the constant 0 outside the host tests. In the
//! `host-test` build the mode is per thread. Pinned in
//! tests/vivante_loop_hang_knob.rs.

/// Mode 0: the stream as without the knob.
pub const STREAM: i32 = 0;
/// Mode 1: half the vertices in flight.
pub const HALF_VERTICES: i32 = 1;
/// Mode 2: a stall at the end of the frame's stream.
pub const FRAME_END_STALL: i32 = 2;
/// Mode 3: no instruction prefetch.
pub const NO_PREFETCH: i32 = 3;

/// The mode as it stands: [`STREAM`] unless the setter set it.
pub fn mode() -> i32 {
    #[cfg(feature = "host-test")]
    {
        MODE.with(|m| m.get())
    }
    #[cfg(all(feature = "test-knobs", not(feature = "host-test")))]
    {
        MODE.load(core::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(any(feature = "test-knobs", feature = "host-test")))]
    {
        STREAM
    }
}

/// Whether `VS_LOAD_BALANCING` takes the halved word.
pub fn half_vertices() -> bool {
    mode() == HALF_VERTICES
}

/// Whether a stream ends with one more FE to PE stall.
pub fn frame_end_stall() -> bool {
    mode() == FRAME_END_STALL
}

/// Whether a draw writes the two instruction prefetches.
pub fn prefetch() -> bool {
    mode() != NO_PREFETCH
}

/// The `VS_LOAD_BALANCING` word a draw writes for the linked program's
/// `word`: itself, or under [`HALF_VERTICES`] with its low 8 bits halved.
pub fn vs_load_balancing(word: u32) -> u32 {
    if half_vertices() {
        word & !0xff | (word & 0xff) >> 1
    } else {
        word
    }
}

#[cfg(feature = "host-test")]
std::thread_local! {
    static MODE: core::cell::Cell<i32> = const { core::cell::Cell::new(STREAM) };
}

#[cfg(all(feature = "test-knobs", not(feature = "host-test")))]
static MODE: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(STREAM);

/// The C knob: the mode of the draws and submits from now on; returns the
/// previous mode. A test knob: it exists only with the `test-knobs` feature.
/// In the host-test build it sets the calling thread's mode.
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_loop_hang(mode: i32) -> i32 {
    #[cfg(feature = "host-test")]
    {
        MODE.with(|m| m.replace(mode))
    }
    #[cfg(not(feature = "host-test"))]
    {
        use core::sync::atomic::Ordering::Relaxed;
        /* single-threaded by contract: a load and a store, no swap, so a
         * core without atomic read-modify-write builds it too */
        let was = MODE.load(Relaxed);
        MODE.store(mode, Relaxed);
        was
    }
}
