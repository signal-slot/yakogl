// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Room in the compiler's keep region for the application's shaders: a
//! child of `gl::draw`, in a `gpu-powervr` build with the online compiler
//! only (issue #29236).
//!
//! A vertex-input variant (`draw_vtx.rs`) or a uniform-value variant
//! (`draw_uvar.rs`) only makes a draw faster: without it the draw takes the
//! program's own shader. An application's shader is not optional. So a
//! variant never makes the application's compile or link fail: when one is
//! refused for want of keep room ([`VARIANT_NO_ROOM`], -ENOMEM),
//! [`with_room`] gives back the least recently used variants of every
//! program and compiles again, until it fits or no variant is left.
//!
//! The compiler itself leaves a reserve that such a variant does not take
//! (`shaderc::online::backend::SPEED_VARIANT_RESERVE_DIV`): the draw's
//! other compiles (a blend variant, which a draw cannot go without) still
//! find room, and they cannot give variants back from inside a draw.

use super::*;

/// The least recently used variant of every program, by
/// [`variant_tick`] stamp, given back: `true` when there was one.
fn evict_oldest() -> bool {
    // SAFETY: single-threaded by contract; called from the compile and link
    // entry points, never inside a draw, so no other reference to STATE is
    // live (as `invalidate_program_in`).
    let st = unsafe { STATE.get() };
    let now = VARIANT_TICK.load(Ordering::Relaxed);
    let mut best: Option<(u32, usize, usize, bool, usize)> = None; /* (age, group, program, uniform?, slot) */
    for (g, progs) in st.pg.iter().enumerate() {
        for (k, pg) in progs.iter().enumerate() {
            let found = [(pg.vtx.oldest(now), false), (pg.uni.oldest(now), true)];
            for (o, uni) in found {
                if let Some((stamp, slot)) = o {
                    let age = now.wrapping_sub(stamp);
                    if best.is_none_or(|b| age > b.0) {
                        best = Some((age, g, k, uni, slot));
                    }
                }
            }
        }
    }
    let Some((_, g, k, uni, slot)) = best else {
        return false;
    };
    let pg = &mut st.pg[g][k];
    if uni {
        pg.uni.evict(slot);
    } else {
        pg.vtx.evict(slot);
    }
    EVICTED.fetch_add(1, Ordering::Relaxed);
    true
}

/// Variants given back for an application's compile since the start, for
/// the host tests.
static EVICTED: AtomicU32 = AtomicU32::new(0);

/// The variants [`with_room`] has given back since the library started.
#[cfg(feature = "host-test")]
pub fn variants_evicted() -> u32 {
    EVICTED.load(Ordering::Relaxed)
}

/// Run `compile`, an application's compile or link step that returns the
/// back end's code; while it is refused for want of keep room, give back
/// variants and run it again. One variant first, then twice as many each
/// round (a compile is milliseconds; a freed record's run may not be where
/// the compile needs it), until it fits or no variant is left. The last
/// return is the result.
pub(crate) fn with_room(mut compile: impl FnMut() -> i32) -> i32 {
    let mut rc = compile();
    let mut batch = 1u32;
    while rc == VARIANT_NO_ROOM {
        let mut freed = 0;
        while freed < batch && evict_oldest() {
            freed += 1;
        }
        if freed == 0 {
            break;
        }
        rc = compile();
        batch = batch.saturating_mul(2);
    }
    rc
}
