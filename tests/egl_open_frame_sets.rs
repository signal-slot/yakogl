// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The frame set a frame takes when a page was parked and taken up again
//! (docs/notes/egl-open-frame-across-make-current.md, section 6, "The next
//! frame set"; issue #31691).
//!
//! A frame waits for the kick that last used the frame set it takes. The
//! rotation `cur + 1` is right while every frame is submitted from the set
//! it began in, in order. A page taken up again is submitted after the
//! window frame recorded meanwhile, from an older set: the rotation then
//! gave the page's next frame the window kick's set, the kick posted just
//! before the page's, and waited for it while older sets were free.
//!
//! * A draws a page (parked at the switch), B draws and swaps a window
//!   frame, A takes the page up again and submits it, A begins the next
//!   page frame: that frame takes the set whose kick is the oldest, not
//!   the window kick's and not the page kick's, and waits for neither;
//! * the same over several page frames: no frame takes the set of either
//!   of the two kicks posted last;
//! * with three sets, the fewest that park: not the set of the kick posted
//!   last;
//! * with the option off (every build's default), or with two sets (nothing
//!   parks), the order is the rotation of before, whatever the contexts do.
//!
//! The rig is tests/common/pvr_egl_rig.rs: the real EGL, GL core and
//! PowerVR back end over a host OSAL that records; nothing is rasterised.
//! A kick's frame set is known by its control stream's address.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test egl_open_frame_sets
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-powervr", feature = "shaderc-online"))]

#[path = "common/pvr_egl_rig.rs"]
mod rig;
use rig::*;

use yakogl::gl::program::glUseProgram;
use yakogl::gl::state::{glFinish, glFlush};

/// The frame set of a kick: each set has its own control stream.
fn set_of(k: &Kick) -> u64 {
    k.k.geom.vdm_ctrl_stream_base
}

/// The page frames of the issue, `frames` of them, every kick from the
/// rig's start on (the set-up's kicks too: they used frame sets). Each: A
/// draws half the page, B draws and swaps a window frame, A draws the rest
/// and submits the page.
fn page_frames(setup: Setup, frames: usize) -> (Vec<Kick>, Rig) {
    let r = rig(setup);
    let _pg = page();
    r.to_b();
    let flat = program_flat();
    vertices();
    r.to_a();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    for _ in 0..frames {
        clear();
        draw(3, PAGE);
        r.to_b();
        // SAFETY: plain GL calls.
        unsafe { glUseProgram(flat) };
        clear();
        draw(15, WINDOW);
        r.swap_b();
        r.to_a();
        draw(9, PAGE);
        // SAFETY: plain GL calls.
        unsafe { glFlush() };
    }
    (kicks(), r)
}

/// The fence of the kick that last used `set` among `before` (0: none).
fn last_use(before: &[Kick], set: u64) -> i64 {
    before.iter().filter(|k| set_of(k) == set).map(|k| k.fence).max().unwrap_or(0)
}

/// Every frame set seen in `kicks`.
fn sets_seen(kicks: &[Kick]) -> Vec<u64> {
    let mut sets: Vec<u64> = kicks.iter().map(set_of).collect();
    sets.sort_unstable();
    sets.dedup();
    sets
}

#[test]
fn the_frame_after_a_page_taken_up_again_takes_the_set_of_the_oldest_kick() {
    let (kicks, r) = page_frames(Setup::PARKS, 3);
    assert_eq!(parked_counters(), (3, 3, 0), "each page was parked and taken up again: {:?}", logs());
    let n = kicks.len();
    /* the last four kicks: window, page, window, page */
    let [a, b, _w, c] = &kicks[n - 4..] else { panic!("{kicks:?}") };
    assert_eq!((a.width, &a.draws[a.draws.len() - 1..]), (WINDOW, &[15][..]));
    assert_eq!((b.width, &b.draws[..]), (PAGE, &[3, 9][..]), "the page is one kick");
    assert_eq!((c.width, &c.draws[..]), (PAGE, &[3, 9][..]));
    assert_ne!(set_of(c), set_of(a), "not the set of the window kick posted before the page's");
    assert_ne!(set_of(c), set_of(b), "not the set of the page kick just posted");
    /* the set whose kick was the oldest when the frame began: no other set
     * has an older kick among those before it (a set with no kick yet is
     * the oldest of all) */
    let before = &kicks[..n - 2];
    let took = last_use(before, set_of(c));
    let all = sets_seen(&kicks);
    assert_eq!(all.len(), 4, "every set was in use");
    assert!(all.iter().all(|&s| s == set_of(c) || last_use(before, s) >= took), "the oldest: {took}");
    /* and the frame did not wait for either of the two kicks posted
     * last: the waits from the page kick's submit to the next submit are
     * those of the frames that begin there (this one, then the window's);
     * the window's swap, which waits for the window's frame before, is
     * after that submit */
    let ev = events();
    let begin = submit_at(&ev, b.fence).expect("the page's submit");
    let end = begin + 1 + ev[begin + 1..].iter().position(|e| matches!(e, Ev::Submit(_))).expect("a later submit");
    let waited = |f: i64| ev[begin..end].contains(&Ev::Wait(f));
    assert!(!waited(a.fence) && !waited(b.fence), "{:?}", &ev[begin..end]);
    drop(r);
}

/// No kick of `kicks` from the fourth on is in the frame set of one of the
/// kicks its frame must not wait for. The kicks alternate window, page. A
/// page begins before the window frame whose kick is posted before its
/// own, so the kicks posted last when it begins are the two before that
/// one: the page's set is not theirs, and not the window frame's, which
/// was recorded beside it. A window frame begins when the kick before its
/// own is posted: with `window_back` 2 its set is neither of the two
/// before it, with 1 not the one before it.
fn sets_are_not_those_of_the_last_kicks(kicks: &[Kick], window_back: usize) {
    for (i, k) in kicks.iter().enumerate().skip(3) {
        let back = if k.width == PAGE { 3 } else { window_back };
        for (j, earlier) in kicks.iter().enumerate().take(i).skip(i - back) {
            assert_ne!(set_of(k), set_of(earlier), "kick {i} took the set of kick {j}: {kicks:?}");
        }
    }
}

#[test]
fn no_frame_takes_the_set_of_the_two_kicks_posted_last() {
    let (kicks, r) = page_frames(Setup::PARKS, 6);
    assert_eq!(sets_seen(&kicks).len(), 4);
    sets_are_not_those_of_the_last_kicks(&kicks, 2);
    drop(r);
}

#[test]
fn with_three_sets_the_next_frame_does_not_take_the_set_of_the_kick_posted_last() {
    let (kicks, r) = page_frames(Setup { sets: 3, ..Setup::PARKS }, 4);
    assert_eq!(parked_counters(), (4, 4, 0), "{:?}", logs());
    assert_eq!(sets_seen(&kicks).len(), 3);
    /* two sets rotate beside the parked page's: the window frame can keep
     * clear of the kick posted last only */
    sets_are_not_those_of_the_last_kicks(&kicks, 1);
    drop(r);
}

/// The order of before: kick `i` is recorded into set `i mod sets`, up to
/// the name of the first.
fn is_the_rotation(kicks: &[Kick], sets: usize) {
    assert!(kicks.len() >= 2 * sets, "enough kicks to see the order: {}", kicks.len());
    assert_eq!(sets_seen(kicks).len(), sets);
    for (i, k) in kicks.iter().enumerate() {
        if i >= sets {
            assert_eq!(set_of(k), set_of(&kicks[i - sets]), "kick {i} is not in the set of kick {}", i - sets);
        }
        for (j, earlier) in kicks.iter().enumerate().take(i).skip(i.saturating_sub(sets - 1)) {
            assert_ne!(set_of(k), set_of(earlier), "kicks {j} and {i} share a set");
        }
    }
}

#[test]
fn with_the_option_off_the_sets_are_taken_in_rotation() {
    for sets in [4, 3, 2] {
        let (kicks, r) = page_frames(Setup { sets, ..Setup::TODAY }, 4);
        assert_eq!(parked_counters(), (0, 0, 0));
        is_the_rotation(&kicks, sets as usize);
        drop(r);
    }
}

#[test]
fn with_two_sets_nothing_parks_and_the_sets_are_taken_in_rotation() {
    let (kicks, r) = page_frames(Setup { sets: 2, ..Setup::PARKS }, 4);
    assert_eq!(parked_counters(), (0, 0, 0));
    is_the_rotation(&kicks, 2);
    drop(r);
}

#[test]
fn one_context_takes_the_sets_in_rotation_with_the_option_on() {
    let r = rig(Setup::PARKS);
    let _pg = page();
    // SAFETY: plain GL calls.
    unsafe { glFinish() };
    for _ in 0..9 {
        clear();
        draw(3, PAGE);
        // SAFETY: plain GL calls.
        unsafe { glFlush() };
    }
    assert_eq!(parked_counters(), (0, 0, 0));
    is_the_rotation(&kicks(), 4);
    drop(r);
}
