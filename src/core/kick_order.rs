// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The order of kick ids (`YakoglBackend::kick_id`) across the wrap of their
//! 32-bit counter (issue #29208).
//!
//! A back end counts the kicks it submits in a `u32`, `last` below: the id
//! of the last one submitted, 0 before the first. The kick being recorded
//! has the id [`next`]`(last)`.
//!
//! # Ids no kick has
//!
//! * 0 is "no kick" everywhere (a stamp never set, `wait_kick(0)`), so the
//!   counter never passes through it. A caller tests an id for 0 before it
//!   orders it.
//! * 1 is the first kick since the start, and no other: after `u32::MAX`
//!   comes 2. The GL core names the last kick submitted by
//!   `kick_id().wrapping_sub(1)` (the EGL and GL syncs, a window's swap, the
//!   queries). Were the kick after `u32::MAX` 1, that would be 0, "no kick",
//!   while `u32::MAX` still runs. With 2 it is 1, which lies after
//!   `u32::MAX` and before 2: a back end that asks "is this id at or after
//!   the kick in flight" ([`at_or_before`]`(in_flight, id)`) answers it as
//!   `u32::MAX`, with no case of its own.
//!
//! # How far apart two ids may be
//!
//! [`before`] and [`at_or_before`] are right for two ids less than 2^31
//! apart. The ids a back end orders are those of its kicks in flight, a few
//! back from `last`, against an id it is asked about. That one may be a
//! stamp of any age: 2^31 kicks old or older, it can read as at or after the
//! kick in flight, which costs a wait for that kick and never skips one.
//! Whether an id is still to be submitted is asked by [`is_recording`], an
//! equality, so an old stamp does not read as pending for 2^31 kicks.

/// The id after `last`: the kick being recorded when `last` was the last one
/// submitted. Never 0, and 1 only after 0 (the module's rule).
#[inline]
pub const fn next(last: u32) -> u32 {
    match last {
        u32::MAX => 2,
        _ => last + 1,
    }
}

/// Is `id` the kick being recorded, not submitted yet, when `last` is the
/// last one submitted? The only id a back end hands out before its submit.
#[inline]
pub const fn is_recording(id: u32, last: u32) -> bool {
    id == next(last)
}

/// Is kick `a` kick `b`, or one submitted before it?
#[inline]
pub const fn at_or_before(a: u32, b: u32) -> bool {
    b.wrapping_sub(a) < 1 << 31
}

/// Was kick `a` submitted before kick `b`?
#[inline]
pub const fn before(a: u32, b: u32) -> bool {
    a != b && at_or_before(a, b)
}

/// How many kicks after `id` kick `now` is, `id` not being after `now`: the
/// age of a stamp, the ids no kick has left out. Any age below the
/// counter's period is exact.
#[inline]
pub const fn age(id: u32, now: u32) -> u32 {
    let d = now.wrapping_sub(id);
    if now < id {
        d.saturating_sub(2) /* 0 and 1, which the wrap left out */
    } else {
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counter_gives_no_kick_0_and_only_the_first_1() {
        assert_eq!(next(0), 1);
        assert_eq!(next(1), 2);
        assert_eq!(next(u32::MAX - 1), u32::MAX);
        assert_eq!(next(u32::MAX), 2);
    }

    #[test]
    fn only_the_next_id_is_recording() {
        for last in [0, 1, 2, 1000, 1 << 31, u32::MAX - 1, u32::MAX] {
            assert!(is_recording(next(last), last));
            assert!(!is_recording(last, last));
            assert!(!is_recording(next(last).wrapping_sub(1), last), "the GL core's id of the last kick, {last}");
        }
    }

    #[test]
    fn ids_are_ordered_across_the_wrap() {
        let mut ids = vec![u32::MAX - 3];
        for _ in 0..7 {
            ids.push(next(ids[ids.len() - 1]));
        }
        for (i, &a) in ids.iter().enumerate() {
            for (k, &b) in ids.iter().enumerate() {
                assert_eq!(at_or_before(a, b), i <= k, "{a} {b}");
                assert_eq!(before(a, b), i < k, "{a} {b}");
                if i <= k {
                    assert_eq!(age(a, b), (k - i) as u32, "{a} {b}");
                }
            }
        }
    }

    #[test]
    fn the_gl_cores_id_of_the_last_kick_stands_for_u32_max() {
        let id = next(u32::MAX).wrapping_sub(1);
        assert_ne!(id, 0);
        assert!(at_or_before(u32::MAX, id) && before(id, next(u32::MAX)));
    }

    #[test]
    fn away_from_the_wrap_the_order_is_the_plain_one() {
        let ids = [1u32, 2, 3, 500, 1 << 20, (1 << 31) - 1, 1 << 31];
        for a in ids {
            for b in ids {
                assert_eq!(at_or_before(a, b), a <= b, "{a} {b}");
                assert_eq!(before(a, b), a < b, "{a} {b}");
            }
        }
    }

    #[test]
    fn the_order_holds_up_to_half_the_range() {
        let a = 0xc000_0000u32;
        assert!(at_or_before(a, a.wrapping_add((1 << 31) - 1)));
        assert!(!at_or_before(a, a.wrapping_add(1 << 31)));
    }
}
