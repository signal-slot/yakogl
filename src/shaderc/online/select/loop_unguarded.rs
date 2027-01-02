// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! The loop-guard knob: the GC7000's loops compiled without the hidden
//! counter that ends them after `loop_limits` head entries
//! (`Sel::loop_convert`), for board runs that look for the cause of the GPU
//! hang in glmark2's `[loop]` scenes (issue #36745). The counter and its two
//! extra jumps are what our loop has and Mesa's does not.
//!
//! Off by default, and only for programs whose loops are known to end: with
//! it on, nothing stops a loop that runs too long (gl_test case 104), and
//! the GPU hangs until the driver resets it. Constant loops of up to
//! `UNROLL_PASSES_MAX` passes are expanded before either form.
//!
//! A shader is compiled under the setting that stands when it compiles: the
//! compile cache keys on it (`online::backend`'s switches, bit 0) and the
//! precompiled table stands aside while it is on.
//!
//! The C setter `gc_debug_set_loop_unguarded(on)` exists only with the
//! `test-knobs` feature; without it [`on`] is false outside the host tests.
//! Mode 9 of the `[loop]` hang knob (`vivante::knob_loop_hang`) turns it on
//! too, whatever this setter says; glmark2 uses that.
//! In the `host-test` build the setting is per thread ([`set`]). gl_test
//! case 281 uses it; pinned in tests/gc_loop_stress.rs.

/// Whether a loop selected now goes without its guard: false unless a test,
/// the setter or the `[loop]` hang knob's mode 9 set it.
pub fn on() -> bool {
    #[cfg(feature = "gpu-vivante")]
    let by_mode9 = crate::vivante::knob_loop_hang::no_loop_guard();
    #[cfg(not(feature = "gpu-vivante"))]
    let by_mode9 = false;
    by_mode9 || by_setting()
}

/// [`on`] without mode 9: the calling thread's setting in the host tests,
/// else the setter's, else false.
fn by_setting() -> bool {
    #[cfg(feature = "host-test")]
    {
        ON.with(|m| m.get())
    }
    #[cfg(all(feature = "test-knobs", not(feature = "host-test")))]
    {
        ON.load(core::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(any(feature = "test-knobs", feature = "host-test")))]
    {
        false
    }
}

#[cfg(feature = "host-test")]
std::thread_local! {
    static ON: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

#[cfg(all(feature = "test-knobs", not(feature = "host-test")))]
static ON: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Host tests: set the knob for this thread's compiles; returns the previous
/// setting.
#[cfg(feature = "host-test")]
pub fn set(on: bool) -> bool {
    ON.with(|m| m.replace(on))
}

/// The C knob: nonzero leaves the guard out of the loops compiled from now
/// on, 0 puts it back; returns the previous setting (0 or 1). A test knob:
/// it exists only with the `test-knobs` feature. In the host-test build it
/// sets the calling thread's setting, as [`set`].
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_loop_unguarded(on: i32) -> i32 {
    #[cfg(feature = "host-test")]
    {
        i32::from(set(on != 0))
    }
    #[cfg(not(feature = "host-test"))]
    {
        use core::sync::atomic::Ordering::Relaxed;
        /* single-threaded by contract: a load and a store, no swap, so a
         * core without atomic read-modify-write builds it too */
        let was = ON.load(Relaxed);
        ON.store(on != 0, Relaxed);
        i32::from(was)
    }
}
