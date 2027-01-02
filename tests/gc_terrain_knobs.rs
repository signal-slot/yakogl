// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
//! GC7000/GC8000: the switch of the slow-kick experiment (issue #1281,
//! `gc_debug_set_stream_slots`, src/vivante/backend.rs) over glmark2's
//! terrain in the scene harness:
//!
//! * never set, and set to its default, every kick's words are the same;
//! * every kick opens with the context init;
//! * 3 and 5 slots are used in turn, with the kicks and the words of 4; 3
//!   slots leave every address alone;
//! * a value out of range is refused and changes nothing.
//!
//! And the kick log itself over the same words: they are the same with its
//! sink as without, and hold the addresses it reports.
//!
//! The words come from a `submit` put in front of the harness's own.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test gc_terrain_knobs
//! cargo test --no-default-features --features host-test,vivante-st,shaderc-online,test-knobs --test gc_terrain_knobs
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online,test-knobs every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante", feature = "shaderc-online", feature = "test-knobs"))]

#[path = "common/gc_scenes.rs"]
mod gc_scenes;

use core::ffi::c_void;
use gc_scenes::{run_full, terrain, Counts, Gpu, Hooks, OSAL};
use std::sync::{Mutex, MutexGuard};
use yakogl::osal::{osal_set_ops, OsalOps};
use yakogl::vivante::backend::{emit_context_init, gc_debug_set_stream_slots};
use yakogl::vivante::cmd::GcCmd;
use yakogl::vivante::kick::GcKick;
use yakogl::vivante::kick_log::{gc_debug_set_kick_log, GcKickLog};

/// The knob and the records are process-global.
static TEST: Mutex<()> = Mutex::new(());
/// Each submitted kick's stream address and words.
static KICKS: Mutex<Vec<(u64, Vec<u32>)>> = Mutex::new(Vec::new());
static LOGS: Mutex<Vec<GcKickLog>> = Mutex::new(Vec::new());
/// The CPU range flushed last but one: `frame_submit` flushes the stream,
/// then the arena, then submits.
static FLUSHED: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" fn flush(cpu: *mut c_void, n: usize) {
    FLUSHED.lock().unwrap().push((cpu as usize, n));
}

unsafe extern "C" fn submit(kick: *const c_void, len: usize) -> i64 {
    // SAFETY: the back end passes a live GcKick.
    let k = unsafe { *(kick as *const GcKick) };
    let flushed = std::mem::take(&mut *FLUSHED.lock().unwrap());
    let &(cpu, n) = flushed.iter().rev().nth(1).expect("the stream's flush, then the arena's");
    assert_eq!(n, k.stream_bytes as usize, "the flush before the arena's is the stream's");
    // SAFETY: the stream's own mapping, `n` bytes written, 8-byte aligned.
    let words = unsafe { core::slice::from_raw_parts(cpu as *const u32, n / 4) }.to_vec();
    KICKS.lock().unwrap().push((k.stream_gpu, words));
    // SAFETY: passed on as it came.
    unsafe { OSAL.submit.unwrap()(kick, len) }
}

static RECORDING: OsalOps = OsalOps { cache_flush: Some(flush), submit: Some(submit), ..OSAL };

unsafe extern "C" fn sink(k: *const GcKickLog) {
    // SAFETY: the back end passes a live record.
    LOGS.lock().unwrap().push(unsafe { *k });
}

struct Run {
    kicks: Vec<(u64, Vec<u32>)>,
    slots: Vec<u32>,
    logs: Vec<GcKickLog>,
    counts: Vec<Counts>,
}

/// One test's turn, the knob at its default before and after it.
struct Turn<'a>(#[allow(dead_code)] MutexGuard<'a, ()>);

impl Turn<'_> {
    fn take() -> Self {
        Turn(TEST.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        gc_debug_set_stream_slots(4);
        gc_debug_set_kick_log(None);
    }
}

fn run() -> Run {
    run_logged(true)
}

/// Terrain's frames, with the kick log's sink set or not.
fn run_logged(log: bool) -> Run {
    KICKS.lock().unwrap().clear();
    LOGS.lock().unwrap().clear();
    let hooks = Hooks {
        after_init: Some(Box::new(|| {
            FLUSHED.lock().unwrap().clear();
            // SAFETY: the harness is single-threaded here; the table is a static.
            unsafe { osal_set_ops(&RECORDING) };
            gc_debug_set_kick_log(log.then_some(sink));
        })),
        ..Hooks::default()
    };
    let (counts, _, _) = run_full(Gpu::Lag, terrain, hooks);
    gc_debug_set_kick_log(None);
    let kicks = std::mem::take(&mut *KICKS.lock().unwrap());
    let logs = std::mem::take(&mut *LOGS.lock().unwrap());
    assert!(kicks.len() > 20, "terrain's kicks were recorded");
    assert_eq!(logs.len(), if log { kicks.len() } else { 0 });
    Run { kicks, slots: logs.iter().map(|k| k.slot).collect(), logs, counts }
}

/// The words a writer makes.
fn written(f: impl FnOnce(&mut GcCmd)) -> Vec<u32> {
    let mut buf = vec![0u32; 1024];
    let mut c = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: 1024, overflow: false };
    f(&mut c);
    assert!(!c.overflow);
    let n = c.used as usize;
    buf.truncate(n);
    buf
}

#[test]
fn the_defaults_change_no_word() {
    let _t = Turn::take();
    let untouched = run();
    assert_eq!(gc_debug_set_stream_slots(4), 0);
    let off = run();
    assert!(untouched.kicks == off.kicks, "the same words at the same addresses");
    assert_eq!((&untouched.slots, &untouched.counts), (&off.slots, &off.counts));
    /* and a switch put back leaves nothing behind */
    assert_eq!(gc_debug_set_stream_slots(5), 0);
    run();
    assert_eq!(gc_debug_set_stream_slots(4), 0);
    assert!(untouched.kicks == run().kicks, "off again is off");
    let init = written(emit_context_init);
    for (_, k) in &untouched.kicks {
        assert_eq!(k[..init.len()], init[..], "a kick opens with the context init");
    }
}

#[test]
fn three_and_five_slots_are_used_in_turn() {
    let _t = Turn::take();
    let four = run();
    for n in [3u32, 5] {
        assert_eq!(gc_debug_set_stream_slots(n), 0);
        let got = run();
        for (i, &s) in got.slots.iter().enumerate() {
            assert_eq!(s, i as u32 % n, "{n} slots, kick {i}");
        }
        let buffers: std::collections::BTreeSet<u64> = got.kicks.iter().map(|k| k.0).collect();
        assert_eq!(buffers.len(), n as usize, "a slot is one stream buffer");
        assert_eq!(got.kicks.len(), four.kicks.len());
        for (a, b) in got.kicks.iter().zip(&four.kicks) {
            assert_eq!(a.1.len(), b.1.len(), "only addresses may differ");
        }
    }
    /* three slots: the buffers of the first three, and a kick in the slot it
     * has with four is the same kick, word for word */
    assert_eq!(gc_debug_set_stream_slots(3), 0);
    let three = run();
    let mut same = 0;
    for (i, (a, b)) in three.kicks.iter().zip(&four.kicks).enumerate() {
        if three.slots[i] == four.slots[i] {
            assert!(a == b, "kick {i}: an address outside the slot's own buffers moved");
            same += 1;
        }
    }
    assert!(same > 3, "{same} kicks compared past the first lap");
}

#[test]
fn an_unknown_value_is_refused_and_changes_nothing() {
    let _t = Turn::take();
    let off = run();
    for n in [0, 1, 2, 6, u32::MAX] {
        assert!(gc_debug_set_stream_slots(n) < 0, "{n} slots");
    }
    assert!(off.kicks == run().kicks);
}

#[test]
fn the_kick_log_changes_no_word_and_names_addresses_in_the_stream() {
    let _t = Turn::take();
    let (with, without) = (run_logged(true), run_logged(false));
    assert!(with.kicks == without.kicks, "the same words at the same addresses, kick for kick");
    assert_eq!(with.counts, without.counts);
    for (k, (_, words)) in with.logs.iter().zip(&with.kicks) {
        let a = &k.addrs;
        assert!(a.num_streams != 0 && a.stream_gpu[0] != 0, "{k:?}");
        /* the textures' addresses are in descriptors, outside the stream */
        for gpu in a.stream_gpu.iter().chain([&a.index_gpu, &a.depth_gpu]).filter(|g| **g != 0) {
            assert!(words.contains(gpu), "{gpu:#x} is not in its kick's stream: {k:?}");
        }
    }
    /* the terrain draw: two textures in its vertex stage, a depth target */
    assert!(with.logs.iter().any(|k| k.addrs.num_vs_textures == 2 && k.addrs.depth_gpu != 0));
}
