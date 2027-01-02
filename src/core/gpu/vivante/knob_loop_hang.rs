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
//! | [`NXP_WINDOW`] (4) | `VS_HALTI5_OUTPUT_COUNT` and `VS_HALTI5_UNK008A0` as NXP's driver writes them ([`vs_window`](super::vs_window)) |
//! | [`NXP_WINDOW_BALANCE`] (5) | mode 4, and the low 8 bits of `VS_LOAD_BALANCING` 0x80, as NXP's |
//! | [`DRAW_FE_STALL`] (6) | directly before a draw an FE to PE semaphore and STALL command in place of the RA to PE tokens |
//! | [`NO_ICACHE_INVALIDATE`] (7) | no `VS_ICACHE_INVALIDATE` at a stream's start |
//! | [`NXP_WINDOW_USC`] (8) | mode 4, and `GL_USC_CONTROL` = [`USC_CONTROL_NXP`] at a stream's start |
//! | [`NO_LOOP_GUARD`] (9) | as mode 0; the shader compiler leaves the hidden guard counter out of every loop |
//!
//! Modes 4 to 8 are the differences from the stream NXP's driver was seen to
//! write on the i.MX 8M Nano EVK. On the STM32MP257F the window words of
//! modes 4, 5 and 8 are derived from that part's cache sizes
//! ([`vs_window`](super::vs_window)), not seen from a vendor driver; mode 5
//! writes 0x80 into its `VS_LOAD_BALANCING` too, and mode 8 also writes
//! `GL_USC_CONTROL`, with the same [`USC_CONTROL_NXP`]. On the i.MX 8M Nano NXP's window
//! words are the default ([`DEFAULT_PARTS`](super::vs_window::DEFAULT_PARTS)),
//! so there every mode writes them: mode 4 is mode 0's stream, mode 5 changes
//! only the load-balancing byte and mode 8 only adds `GL_USC_CONTROL`. The
//! words the Nano wrote before are in no mode.
//!
//! The load-balancing word and the two window words are in the shader state
//! group, which the open stream keeps while its key is unchanged; the key
//! holds [`shader_group_mode`] (`vivante::backend`'s `shader_key`), so the
//! next draw after a switch writes the new words. The prefetches and the
//! stalls are in no group: they follow the mode at each draw and at each
//! submit. What modes 7 and 8 change at a stream's start follows the mode the
//! stream is opened under; a switch inside a stream reaches it in the next
//! one. `GL_USC_CONTROL` splits the cache the draws in flight use, so it is
//! written there only, and no other mode writes it back: leaving mode 8 for
//! a clean control takes a GPU reset.
//!
//! Mode 7 leaves nothing in the stream that drops old shader code from the
//! instruction cache: a program at an address another one had before may run
//! the old code. A wrong picture under it is no finding about the hang.
//!
//! Mode 9 changes the programs, not the stream: a shader compiled under it
//! has loops without the counter that ends them
//! (src/shaderc/online/select/loop_unguarded.rs, which asks
//! [`no_loop_guard`]). Set it before the first shader compiles and keep it
//! through the first draw, which may compile too. Nothing stops a long loop
//! under it: it is for loops known to end.
//!
//! `VS_LOAD_BALANCING` has hung a board before, with values the formula does
//! not give (docs/notes/gc-vs-load-balancing.md, section 2): modes 1 and 5
//! are for a board that can be power-cycled.
//!
//! How a board session selects it: the C setter
//! `gc_debug_set_loop_hang(mode)` (returns the previous mode) exists only in
//! a library built with the crate's `test-knobs` feature; the glmark2
//! sample's `GLMARK2_GC_LOOP_HANG_MODE_<n>` options call it. Without the
//! feature [`mode`] is the constant 0 outside the host tests. In the
//! `host-test` build the mode is per thread. Pinned in
//! tests/vivante_loop_hang_knob.rs.

use super::vs_window::{VsCache, VsWindowWords};

/// Mode 0: the stream as without the knob.
pub const STREAM: i32 = 0;
/// Mode 1: half the vertices in flight.
pub const HALF_VERTICES: i32 = 1;
/// Mode 2: a stall at the end of the frame's stream.
pub const FRAME_END_STALL: i32 = 2;
/// Mode 3: no instruction prefetch.
pub const NO_PREFETCH: i32 = 3;

/// Mode 4: the vertex-window words of NXP's driver (the i.MX 8M Nano's default).
pub const NXP_WINDOW: i32 = 4;
/// Mode 5: mode 4 and NXP's low byte of `VS_LOAD_BALANCING`.
pub const NXP_WINDOW_BALANCE: i32 = 5;
/// Mode 6: the front end, not the rasteriser, waits for the PE before a draw.
pub const DRAW_FE_STALL: i32 = 6;
/// Mode 7: no instruction cache invalidate at a stream's start.
pub const NO_ICACHE_INVALIDATE: i32 = 7;
/// Mode 8: mode 4 and NXP's `GL_USC_CONTROL`.
pub const NXP_WINDOW_USC: i32 = 8;
/// Mode 9: loops compiled without the hidden guard counter.
pub const NO_LOOP_GUARD: i32 = 9;

/// `GL_USC_CONTROL` (0x3884) as NXP's kernel driver writes it in its context.
pub const USC_CONTROL_NXP: u32 = 0x0002_0002;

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

/// Whether a stream ends with one more FE to PE stall.
pub fn frame_end_stall() -> bool {
    mode() == FRAME_END_STALL
}

/// Whether a draw writes the two instruction prefetches.
pub fn prefetch() -> bool {
    mode() != NO_PREFETCH
}

/// The cache sizes of the built part, where they are known.
fn window_cache() -> Option<VsCache> {
    VsCache::of(super::profile::ACTIVE)
}

/// The two window words of a draw with `outputs` vertex outputs under modes
/// 4, 5 and 8; `None`: the draw writes the part's default
/// (`vivante::shader::vs_window_words`).
pub fn vs_window(outputs: u32) -> Option<VsWindowWords> {
    match mode() {
        NXP_WINDOW | NXP_WINDOW_BALANCE | NXP_WINDOW_USC => window_cache().map(|c| c.words(outputs)),
        _ => None,
    }
}

/// Whether the front end waits for the PE directly before a draw, in place
/// of the rasteriser.
pub fn draw_fe_stall() -> bool {
    mode() == DRAW_FE_STALL
}

/// Whether a stream starts with `VS_ICACHE_INVALIDATE`.
pub fn icache_invalidate() -> bool {
    mode() != NO_ICACHE_INVALIDATE
}

/// The `GL_USC_CONTROL` word a stream starts with, if any.
pub fn usc_control() -> Option<u32> {
    (mode() == NXP_WINDOW_USC && window_cache().is_some()).then_some(USC_CONTROL_NXP)
}

/// Whether a loop compiled now goes without its guard counter (the shader
/// compiler's `loop_unguarded::on` asks).
pub fn no_loop_guard() -> bool {
    mode() == NO_LOOP_GUARD
}

/// The mode as the shader state group's key holds it: 0 for the modes that
/// change no word of the group.
pub fn shader_group_mode() -> u32 {
    match mode() {
        m @ (HALF_VERTICES | NXP_WINDOW | NXP_WINDOW_BALANCE | NXP_WINDOW_USC) => m as u32,
        _ => 0,
    }
}

/// The `VS_LOAD_BALANCING` word a draw writes for the linked program's
/// `word`: itself, under [`HALF_VERTICES`] with its low 8 bits halved, or
/// under [`NXP_WINDOW_BALANCE`] with 0x80 there.
pub fn vs_load_balancing(word: u32) -> u32 {
    match mode() {
        HALF_VERTICES => word & !0xff | (word & 0xff) >> 1,
        NXP_WINDOW_BALANCE if window_cache().is_some() => word & !0xff | 0x80,
        _ => word,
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
