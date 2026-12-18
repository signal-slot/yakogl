// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The rest of one millisecond of [`super::render::wait_for`]: the spin
//! between two reads of the fragment UFO, or, with the feature
//! `pvr-irq-wait` (`CONFIG_YAKOGL_DRV_GPU_PVR_IRQ_WAIT`, candidate 7 of
//! docs/notes/am62p-slow-terrain.md), a sleep on the GPU interrupt
//! (docs/notes/pvr-irq-wait.md, section 3).
//!
//! The wait's loop counts milliseconds: each pass does its per-millisecond
//! duties (FWCCB service, re-ring, re-post, the stop, the HWR check) and
//! then [`rest_of_ms`]. That function spends exactly one millisecond of
//! waiting unless the fence is reached, whatever wakes it: an interrupt
//! that ends a sleep early is followed by a read of the fence and another
//! sleep for what is left of the millisecond. So the pass index stays the
//! elapsed milliseconds, and the re-post, the stop and the timeout keep
//! their times. (Counting a pass as a millisecond while an interrupt can end
//! it early would bring all three early.)
//!
//! This file reads nothing of the crate (tests/pvr_irq_wait.rs compiles it
//! by path).

/// The microseconds of waiting in one millisecond of a fence wait.
pub const MS_US: u32 = 1000;

/// What [`rest_of_ms`] needs of the wait: the fence read and the two ways
/// to pass time.
pub trait MsWait {
    /// Has the fence been reached? (A fresh read.)
    fn reached(&mut self) -> bool;
    /// Spin `us` microseconds (`k_busy_wait`).
    fn busy_wait_us(&mut self, us: u32);
    /// Sleep on the GPU interrupt for at most `us` microseconds (`us > 0`):
    /// the microseconds slept, or a negative errno when the interrupt is not
    /// on (the ops hook `wait_irq_us`).
    fn wait_irq_us(&mut self, us: u32) -> i32;
}

/// Wait out the rest of one millisecond of a fence wait, reading the fence
/// after each step but the last (the next pass's first read is that one).
/// True as soon as a read sees the fence reached.
///
/// Without `irq` this is the poll: [`MS_US`] / `poll_us` spins of
/// `poll_us` (`poll_us` divides [`MS_US`]), the call sequence the wait has
/// had since the 20 us poll. With `irq` it sleeps on the interrupt for
/// what is left of the millisecond, counting the microseconds each sleep
/// says it slept (at least 1 per wake, so a hook that keeps answering 0
/// still ends the millisecond); a negative answer (the interrupt is not on
/// yet) polls the rest of the millisecond as without `irq`.
pub fn rest_of_ms<W: MsWait>(w: &mut W, irq: bool, poll_us: u32) -> bool {
    let mut left = MS_US;
    if irq {
        loop {
            let slept = w.wait_irq_us(left);
            if slept < 0 {
                break;
            }
            left -= (slept as u32).clamp(1, left);
            if left == 0 {
                return false;
            }
            if w.reached() {
                return true;
            }
        }
    }
    while left > poll_us {
        w.busy_wait_us(poll_us);
        left -= poll_us;
        if w.reached() {
            return true;
        }
    }
    w.busy_wait_us(left);
    false
}
