// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The vertex-output quarter knob: field C of `VS_HALTI5_UNK008A0` at the
//! quarter of Mesa's value the GC7000UL takes, on a part that takes Mesa's,
//! for an A/B run on the STM32MP257F-DK (docs/notes/gc-vs-output-unk008a0.md,
//! gl_test case 262).
//!
//! With this knob on, `vivante::shader::vs_halti5_unk008a0` gives the quarter
//! word (from two outputs on) in every build. Off, the default, the built
//! part's word stands: the quarter on the i.MX8MP's GC7000UL (where the knob
//! therefore changes nothing), Mesa's with `vivante-st`.
//!
//! The word is written at draw time, not kept in a linked program. The open
//! command stream keeps the shader group while its key is unchanged, and the
//! key holds this setting (`vivante::backend`'s `shader_key`), so the next
//! draw after a switch writes the new word.
//!
//! How a board session selects it: the C setter
//! `gc_debug_set_vs_out_quarter(on)` (returns the previous setting) exists
//! only in a library built with the crate's `test-knobs` feature, as the
//! lane-z knob's setter; without it nothing sets the knob outside the host
//! tests and [`on`] is false. In the `host-test` build the setting is per
//! thread ([`set`]). Pinned in tests/vivante_st_vs_out_quarter.rs.

/// Whether the quarter word is asked for: the knob as it stands, false unless
/// a test or the setter set it.
pub fn on() -> bool {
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

/// Host tests: set the knob for this thread; returns the previous setting.
#[cfg(feature = "host-test")]
pub fn set(on: bool) -> bool {
    ON.with(|m| m.replace(on))
}

/// The C knob: nonzero asks for the quarter word for the draws from now on,
/// 0 for the built part's; returns the previous setting (0 or 1). A test
/// knob: it exists only with the `test-knobs` feature. In the host-test build
/// it sets the calling thread's setting, as [`set`].
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_vs_out_quarter(on: i32) -> i32 {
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
