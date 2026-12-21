// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The colour-output knob: a fragment shader's colour output placed in `t1`,
//! for an A/B run on the STM32MP257F-DK (plan #548 item colorout-t1-option;
//! docs/notes/stm32mp257f-dk-lane-z.md 6.3).
//!
//! Since commit 965d678b9 the allocator places the fragment colour like any
//! value, and dEQP's `div` highp vec3 fragment shader gets it in `t2` while
//! the vec4 one keeps `t1` (pinned in tests/vivante_st_color_out.rs). The
//! DK's `div.highp_vec3_fragment` passed in P9 and fails in later sweeps, so
//! a non-`t1` `ps_color_out_reg` is a suspect. With this knob on, the online
//! compiler's allocator tries `t1` first for the fragment colour output
//! (`shaderc::online::vivante::alloc::allocate_and_encode_placed_preferring`);
//! the fit test still decides, so a shader whose `t1` is busy over the
//! colour's range keeps the register it had. `ps_color_out_reg`, and with it
//! the low byte of `PS_OUTPUT_REG` (`vivante::shader::ps_target_words`),
//! names where the colour went. Only the first colour output is moved.
//!
//! Off by default. It applies on every row, the i.MX8MP's GC7000UL too, so
//! an X2 run can be the control; off, every compile is the one it was
//! before the knob. A shader is compiled under the setting that stands when
//! it compiles; the compile cache keys on it (`shaderc::online::backend`'s
//! switches, bit 7) and the precompiled table stands aside while it is on.
//!
//! How a board session selects it: the C setter `gc_debug_set_colorout_t1(on)`
//! (returns the previous setting) exists only in a library built with the
//! crate's `test-knobs` feature (CONFIG_YAKOGL_TEST_KNOBS in a Zephyr image,
//! YAKOGL_TEST_KNOBS in a CMake build), as the lane-z knob's setter. Without
//! `test-knobs` nothing sets it outside the host tests and [`on`] is false.
//! In the `host-test` build the setting is per thread ([`set`]). Pinned in
//! tests/vivante_st_color_out_t1.rs.

/// Whether a fragment shader compiled now tries `t1` first for its colour
/// output: the knob as it stands, false unless a test or the setter set it.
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

/// Host tests: set the knob for this thread's compiles; returns the previous
/// setting.
#[cfg(feature = "host-test")]
pub fn set(on: bool) -> bool {
    ON.with(|m| m.replace(on))
}

/// The C knob: nonzero places the fragment colour output in `t1` for the
/// shaders compiled from now on (where it fits), 0 leaves the allocator's
/// choice; returns the previous setting (0 or 1), so a caller can put it
/// back. A test knob: it exists only with the `test-knobs` feature. In the
/// host-test build it sets the calling thread's setting, as [`set`].
#[cfg(feature = "test-knobs")]
#[no_mangle]
pub extern "C" fn gc_debug_set_colorout_t1(on: i32) -> i32 {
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
