// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR fence wait's sleep on the GPU interrupt,
//! `CONFIG_YAKOGL_DRV_GPU_PVR_IRQ_WAIT` (the yakogl-drivers feature
//! `pvr-irq-wait`; candidate 7 of docs/notes/am62p-slow-terrain.md, designed
//! in docs/notes/pvr-irq-wait.md section 3), is off by default, and the wait
//! keeps its millisecond schedule with it on.
//!
//! Two contracts:
//!
//! - the build: the Kconfig entry is a bool inside `if YAKOGL_DRV_GPU_PVR`
//!   whose one default is `n`, CMake turns it into the crate feature, and
//!   the crate's default features do not name it. So a default image keeps
//!   today's wait: no build-time re-ring, the re-post at 20 ms, the 20 us
//!   poll on the AM62P (`YAKOGL_DRV_GPU_PVR_FINE_WAIT`). What a built
//!   image's `.config` holds is Kconfig's to resolve;
//! - the schedule: `driver/rust/src/gpu/pvr/irq_wait.rs` (the rest of one
//!   millisecond of the wait) and `wait_knobs.rs` read nothing of their
//!   crate and are compiled here by path. A fake interrupt that ends every
//!   sleep early does not bring the re-post or the timeout early: each pass
//!   of the wait is one millisecond of elapsed time. The wait loop itself
//!   has its tests beside it on the same simulated clock
//!   (`cargo test -p yakogl-drivers --lib gpu::pvr::render`, `wait_tests`).
//!
//! The Kconfig, the CMake list and the crate's manifest are compiled in
//! (`include_str!`); the test opens nothing.
//!
//! gate: test host-test,gpu-powervr,shaderc-online

#[path = "../driver/rust/src/gpu/pvr/irq_wait.rs"]
mod irq_wait;
// Only DEFAULT and the re-post schedule are used here; tests/pvr_wait_knobs.rs
// covers the rest.
#[allow(dead_code)]
#[path = "../driver/rust/src/gpu/pvr/wait_knobs.rs"]
mod wait_knobs;

use irq_wait::{rest_of_ms, MsWait, MS_US};
use wait_knobs::WaitKnobs;

const KCONFIG: &str = include_str!("../driver/zephyr/Kconfig");
const CMAKE: &str = include_str!("../driver/zephyr/CMakeLists.txt");
const CARGO: &str = include_str!("../driver/rust/Cargo.toml");

const SYMBOL: &str = "YAKOGL_DRV_GPU_PVR_IRQ_WAIT";
const FEATURE: &str = "pvr-irq-wait";

/// The poll step of the AM62P's default build (`pvr-fine-wait`).
const POLL_US: u32 = 20;

/// The lines of the `config <name>` entry: from its header to the next
/// top-level line that is not part of it (another entry, `if`, `endif`, ...).
fn entry<'a>(name: &str) -> Vec<&'a str> {
    let header = format!("config {name}");
    let mut lines = KCONFIG.lines().skip_while(|l| l.trim_end() != header);
    let first = lines.next().unwrap_or_else(|| panic!("no `{header}` in driver/zephyr/Kconfig"));
    let mut out = vec![first];
    out.extend(lines.take_while(|l| l.is_empty() || l.starts_with('\t') || l.starts_with(' ')));
    out
}

/// The attribute lines of an entry that start with `word`, trimmed, without
/// the word.
fn attrs<'a>(lines: &[&'a str], word: &str) -> Vec<&'a str> {
    lines.iter().filter_map(|l| l.trim().strip_prefix(word)).map(str::trim).collect()
}

/// The `if` blocks open at the entry of `name` (top-level `if` and `endif`
/// only, as driver/zephyr/Kconfig writes them).
fn open_ifs(name: &str) -> Vec<String> {
    let at = format!("config {name}");
    let mut stack = Vec::new();
    for l in KCONFIG.lines() {
        if l.trim_end() == at {
            return stack;
        }
        if let Some(cond) = l.strip_prefix("if ") {
            stack.push(cond.trim().to_string());
        } else if l.starts_with("endif") {
            stack.pop().expect("an endif without an if in driver/zephyr/Kconfig");
        }
    }
    panic!("no `{at}` in driver/zephyr/Kconfig");
}

#[test]
fn the_knob_is_a_bool_off_by_default_with_the_powervr_driver() {
    let e = entry(SYMBOL);
    assert!(e.iter().any(|l| l.trim().starts_with("bool ")), "{SYMBOL} is a bool: {e:?}");
    assert_eq!(attrs(&e, "default "), ["n"], "{SYMBOL} is off by default");
    assert!(attrs(&e, "select ").is_empty() && attrs(&e, "imply ").is_empty(), "{e:?}");
    assert_eq!(open_ifs(SYMBOL), ["YAKOGL_DRV_GPU_PVR"], "{SYMBOL} is visible only with the PowerVR driver");
    // Nothing else in the Kconfig turns it on.
    for l in KCONFIG.lines().map(str::trim) {
        let sets = l.starts_with("select ") || l.starts_with("imply ") || l.starts_with("default y");
        assert!(!(sets && l.contains(SYMBOL)), "`{l}` sets {SYMBOL}");
    }
}

#[test]
fn cmake_turns_the_knob_into_the_crate_feature_and_the_crate_keeps_it_off() {
    let cond = format!("if(CONFIG_{SYMBOL})");
    let at = CMAKE.find(&cond).unwrap_or_else(|| panic!("driver/zephyr/CMakeLists.txt has no `{cond}`"));
    let body: Vec<&str> = CMAKE[at..].lines().skip(1).take_while(|l| l.trim() != "endif()").map(str::trim).collect();
    assert_eq!(body, [format!("list(APPEND _yd_features {FEATURE})")], "{cond} only adds the feature");
    // The feature is the PowerVR driver's, and no default.
    let line = format!("{FEATURE} = [\"pvr\"]");
    assert!(CARGO.lines().any(|l| l.trim() == line), "driver/rust/Cargo.toml has no `{line}`");
    let default = CARGO.lines().find(|l| l.trim_start().starts_with("default =")).unwrap_or("");
    assert!(!default.contains(FEATURE), "the crate's default features name {FEATURE}: {default}");
}

#[test]
fn the_default_build_keeps_the_wait_as_it_was() {
    // The wait knobs' Kconfig defaults: no build-time re-ring, the re-post
    // at 20 ms; the experiment options that move them stay off.
    let d = WaitKnobs::DEFAULT;
    assert_eq!((d.rering_ms, d.repost_ms), (0, 20));
    let last = |name: &str| attrs(&entry(name), "default ").last().map(|s| s.to_string());
    assert_eq!(last("YAKOGL_DRV_GPU_PVR_WAIT_RERING_MS").as_deref(), Some("0"));
    assert_eq!(last("YAKOGL_DRV_GPU_PVR_WAIT_REPOST_MS").as_deref(), Some("20"));
    for name in ["YAKOGL_DRV_GPU_PVR_RERING_EVERY_MS", "YAKOGL_DRV_GPU_PVR_REPOST_EARLY"] {
        assert_eq!(attrs(&entry(name), "default "), ["n"], "{name}");
    }
    // The 20 us poll stays the AM62P's default.
    assert_eq!(attrs(&entry("YAKOGL_DRV_GPU_PVR_FINE_WAIT"), "default "), ["y if SOC_AM62P54_A53"]);
    // Without the knob a millisecond is the 20 us poll, a read after each
    // step but the last, as before the knob.
    let mut w = Fake::new(None, None);
    assert!(!rest_of_ms(&mut w, false, POLL_US));
    assert_eq!(w.spins, vec![POLL_US; (MS_US / POLL_US) as usize]);
    assert_eq!(w.reads, MS_US / POLL_US - 1);
    assert_eq!((w.now_us, w.sleeps.len()), (1000, 0));
    // And the 1 ms poll of a build without pvr-fine-wait: one spin.
    let mut w = Fake::new(None, None);
    assert!(!rest_of_ms(&mut w, false, MS_US));
    assert_eq!((w.spins.clone(), w.reads), (vec![MS_US], 0));
}

/// A simulated clock behind [`MsWait`]: the fence is written at `done_at`
/// (None: never); the fake interrupt ends a sleep every `irq_every` us
/// (None: the hook says the interrupt is not on; Some(0): every sleep
/// answers 0 at once) and at the completion.
struct Fake {
    now_us: u64,
    done_at: Option<u64>,
    irq_every: Option<u32>,
    spins: Vec<u32>,
    sleeps: Vec<(u32, i32)>,
    reads: u32,
}

impl Fake {
    fn new(done_at: Option<u64>, irq_every: Option<u32>) -> Fake {
        Fake { now_us: 0, done_at, irq_every, spins: Vec::new(), sleeps: Vec::new(), reads: 0 }
    }
}

impl MsWait for Fake {
    fn reached(&mut self) -> bool {
        self.reads += 1;
        self.done_at.is_some_and(|t| self.now_us >= t)
    }
    fn busy_wait_us(&mut self, us: u32) {
        self.spins.push(us);
        self.now_us += u64::from(us);
    }
    fn wait_irq_us(&mut self, us: u32) -> i32 {
        let slept = match self.irq_every {
            None => -11, // -EAGAIN
            Some(0) => 0,
            Some(p) => {
                let mut end = (self.now_us + u64::from(us)).min((self.now_us / u64::from(p) + 1) * u64::from(p));
                if let Some(t) = self.done_at.filter(|&t| t > self.now_us) {
                    end = end.min(t);
                }
                let s = end - self.now_us;
                self.now_us = end;
                s as i32
            }
        };
        self.sleeps.push((us, slept));
        slept
    }
}

/// The wait's schedule as `gpu::pvr::render::wait_for_knobs` runs it, with
/// its per-millisecond duties reduced to the re-post (the switch
/// `wait_repost` on, as at boot): one pass per millisecond, the fence read
/// first, then the re-post, then [`rest_of_ms`]. The elapsed microseconds
/// at the re-post, and how the wait ended (Ok: the fence, at that time;
/// Err: the timeout, at that time).
fn wait(w: &mut Fake, knobs: WaitKnobs, timeout_ms: u32, irq: bool) -> (Vec<u64>, Result<u64, u64>) {
    let mut reposts = Vec::new();
    for i in 0..timeout_ms {
        if w.reached() {
            return (reposts, Ok(w.now_us));
        }
        if knobs.repost(true, i) {
            reposts.push(w.now_us);
        }
        if rest_of_ms(w, irq, POLL_US) {
            return (reposts, Ok(w.now_us));
        }
    }
    (reposts, Err(w.now_us))
}

#[test]
fn early_interrupts_keep_the_repost_and_the_timeout_at_their_elapsed_times() {
    let k = WaitKnobs::DEFAULT;
    // The poll: the re-post at 20 ms, the timeout after 30 ms.
    let mut w = Fake::new(None, None);
    assert_eq!(wait(&mut w, k, 30, false), (vec![20_000], Err(30_000)));
    // Interrupts that end every sleep after 100 us, or 7 us: the same
    // times, and no spin at all.
    for every in [100, 7, 333] {
        let mut w = Fake::new(None, Some(every));
        assert_eq!(wait(&mut w, k, 30, true), (vec![20_000], Err(30_000)), "an interrupt every {every} us");
        assert!(w.spins.is_empty(), "every {every} us: {:?}", w.spins);
        assert!(w.sleeps.iter().all(|&(us, s)| s > 0 && s as u32 <= us && us <= MS_US), "{:?}", w.sleeps);
    }
    // A hook that answers 0 at once (an interrupt storm): each wake counts
    // 1 us, so a millisecond is 1000 wakes and still ends; the re-post comes
    // after 20 x 1000 wakes and the timeout after 30 x 1000, not earlier.
    let mut w = Fake::new(None, Some(0));
    let (reposts, end) = wait(&mut w, k, 30, true);
    assert_eq!((reposts, end), (vec![0], Err(0)), "the simulated clock stands still");
    assert_eq!(w.sleeps.len(), 30 * MS_US as usize);
    // An early re-post knob moves only the re-post.
    let early = WaitKnobs { rering_ms: 0, repost_ms: 5 };
    let mut w = Fake::new(None, Some(100));
    assert_eq!(wait(&mut w, early, 30, true), (vec![5_000], Err(30_000)));
}

#[test]
fn an_interrupt_ends_the_wait_at_the_completion() {
    let k = WaitKnobs::DEFAULT;
    // The fence moves 1,130 us in: the poll sees it on its next 20 us
    // step, the interrupt at once.
    let mut w = Fake::new(Some(1130), None);
    assert_eq!(wait(&mut w, k, 100, false), (vec![], Ok(1140)));
    let mut w = Fake::new(Some(1130), Some(MS_US));
    assert_eq!(wait(&mut w, k, 100, true), (vec![], Ok(1130)));
    assert_eq!(w.sleeps, [(1000, 1000), (1000, 130)]);
    // A fence that moves 25 ms in under stale interrupts every 100 us: the
    // re-post at 20 ms, the end at the completion.
    let mut w = Fake::new(Some(25_000), Some(100));
    assert_eq!(wait(&mut w, k, 100, true), (vec![20_000], Ok(25_000)));
}

#[test]
fn before_the_interrupt_is_on_the_wait_polls() {
    // The hook answers -EAGAIN until the first kick completed: each
    // millisecond is one refused sleep and then the poll, as without the
    // knob.
    let mut w = Fake::new(Some(1130), None);
    assert_eq!(wait(&mut w, WaitKnobs::DEFAULT, 100, true), (vec![], Ok(1140)));
    assert!(w.spins.iter().all(|&s| s == POLL_US));
    assert_eq!(w.sleeps, [(1000, -11), (1000, -11)]);
    // A sleep cut short and then refused polls only what is left.
    struct Once(Fake, bool);
    impl MsWait for Once {
        fn reached(&mut self) -> bool {
            self.0.reached()
        }
        fn busy_wait_us(&mut self, us: u32) {
            self.0.busy_wait_us(us)
        }
        fn wait_irq_us(&mut self, _us: u32) -> i32 {
            if std::mem::replace(&mut self.1, false) {
                self.0.now_us += 410;
                410
            } else {
                -11
            }
        }
    }
    let mut w = Once(Fake::new(None, None), true);
    assert!(!rest_of_ms(&mut w, true, POLL_US));
    assert_eq!(w.0.now_us, 1000);
    assert_eq!(w.0.spins.iter().sum::<u32>(), 590);
}
