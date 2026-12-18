// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The fence wait's two build-time values and what they make each
//! millisecond of [`super::render::wait_for`] do: when the KCCB doorbell is
//! rung again and when the waited kick is posted again
//! (docs/notes/pvr-rering-knob.md, docs/notes/pvr-fence-wait.md).
//!
//! A Zephyr image gives them as `CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_RERING_MS`
//! (0: no build-time re-ring) and `CONFIG_YAKOGL_DRV_GPU_PVR_WAIT_REPOST_MS`
//! (20), which reach the crate as `YAKOGL_PVR_WAIT_RERING_MS` and
//! `YAKOGL_PVR_WAIT_REPOST_MS` in cargo's environment. The two experiment
//! arms that were there first win over them: the feature
//! `pvr-rering-every-ms` is the period 1, `pvr-repost-early` its own
//! millisecond.
//!
//! This file reads nothing of the crate (tests/pvr_wait_knobs.rs compiles
//! it by path), and every function is `const`: a value out of range stops
//! the build.

/// The re-ring period without a build value: none (the run-time switch
/// `wait_rering` alone decides, on every 8th millisecond).
pub const RERING_MS_DEFAULT: u32 = 0;
/// The longest re-ring period a build may name.
pub const RERING_MS_MAX: u32 = 1000;
/// The re-post's millisecond without a build value.
pub const REPOST_MS_DEFAULT: u32 = 20;
/// The latest re-post a build may name (the earliest is 1).
pub const REPOST_MS_MAX: u32 = 20;

/// What a fence wait does besides reading the fence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitKnobs {
    /// Ring the KCCB doorbell again on every `rering_ms`-th millisecond of
    /// a wait (at `rering_ms`, twice that, ...), whatever the run-time
    /// switch says. 0: only under the switch, at 7, 15, 23 ... ms.
    pub rering_ms: u32,
    /// The millisecond at which the wait's one re-post happens, under the
    /// run-time switch `wait_repost`.
    pub repost_ms: u32,
}

impl WaitKnobs {
    /// No build value: no re-ring without the switch, the re-post at 20 ms.
    pub const DEFAULT: WaitKnobs = WaitKnobs { rering_ms: RERING_MS_DEFAULT, repost_ms: REPOST_MS_DEFAULT };

    /// The build's knobs. `rering_env` and `repost_env` are the build's
    /// `YAKOGL_PVR_WAIT_RERING_MS` and `YAKOGL_PVR_WAIT_REPOST_MS`;
    /// `rering_every_ms` is the feature `pvr-rering-every-ms` and
    /// `repost_early` the feature `pvr-repost-early`'s millisecond, which
    /// both win over the values.
    pub const fn build(
        rering_env: Option<&str>,
        repost_env: Option<&str>,
        rering_every_ms: bool,
        repost_early: Option<u32>,
    ) -> WaitKnobs {
        let rering_ms = match (rering_every_ms, rering_env) {
            (true, _) => 1,
            (false, Some(s)) => ms(s, 0, RERING_MS_MAX),
            (false, None) => RERING_MS_DEFAULT,
        };
        let repost_ms = match (repost_early, repost_env) {
            (Some(v), _) => v,
            (None, Some(s)) => ms(s, 1, REPOST_MS_MAX),
            (None, None) => REPOST_MS_DEFAULT,
        };
        assert!(repost_ms >= 1 && repost_ms <= REPOST_MS_MAX, "the re-post's millisecond is 1-20");
        WaitKnobs { rering_ms, repost_ms }
    }

    /// Is the doorbell rung again in millisecond `i` of a wait (0 is the
    /// first)? `switch` is the run-time `wait_rering`.
    pub const fn rering(&self, switch: bool, i: u32) -> bool {
        if self.rering_ms != 0 {
            i != 0 && i.is_multiple_of(self.rering_ms)
        } else {
            switch && (i & 0x7) == 0x7
        }
    }

    /// Is the waited kick posted again in millisecond `i` of a wait?
    /// `switch` is the run-time `wait_repost`.
    pub const fn repost(&self, switch: bool, i: u32) -> bool {
        switch && i == self.repost_ms
    }
}

/// A build value: decimal digits, `min` to `max`.
pub const fn ms(s: &str, min: u32, max: u32) -> u32 {
    let (b, mut i, mut v) = (s.as_bytes(), 0, 0u32);
    assert!(!b.is_empty() && b.len() <= 4, "a fence-wait knob is a number of milliseconds");
    while i < b.len() {
        assert!(b[i].is_ascii_digit(), "a fence-wait knob is a number of milliseconds");
        v = v * 10 + (b[i] - b'0') as u32;
        i += 1;
    }
    assert!(v >= min && v <= max, "a fence-wait knob is out of its range");
    v
}
