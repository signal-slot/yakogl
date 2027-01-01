// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The GC7000 render pool (issue #24): the shipped
//! `driver/src/vivante/gc_render_pool.h` itself, compiled with `cc` behind a
//! few exported wrappers and loaded with `dlopen`, not a transcription of it.
//!
//! A freed block merges with the free block before it and the one after it, a
//! free block that ends at the bump goes back to the bump, and the padding an
//! aligned allocation skips can be allocated afterwards. Between calls
//! `live + free + dropped == bump - base`, no two free blocks touch and none
//! ends at the bump.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_render_pool
//! ```
//!
//! gate: test host-test,gpu-vivante,shaderc-online
#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use core::ffi::{c_char, c_int, c_void};
use std::ffi::CString;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

extern "C" {
    fn dlopen(path: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// What makes the header's static functions reachable; no pool logic here.
const WRAPPERS: &str = r#"
#include "gc_render_pool.h"
size_t t_bytes(void) { return sizeof(struct gc_pool); }
size_t t_slots(void) { return GC_POOL_FREE_SLOTS; }
void t_init(struct gc_pool *p, size_t base, size_t limit) { gc_pool_init(p, base, limit); }
void t_reset(struct gc_pool *p) { gc_pool_reset(p); }
size_t t_alloc(struct gc_pool *p, size_t size, size_t align) { return gc_pool_alloc(p, size, align); }
void t_free(struct gc_pool *p, size_t off, size_t size) { gc_pool_free(p, off, size); }
void t_stat(const struct gc_pool *p, size_t out[4])
{
	out[0] = p->bump;
	out[1] = p->live;
	out[2] = p->dropped;
	out[3] = p->double_frees;
}
void t_block(const struct gc_pool *p, size_t i, size_t out[2])
{
	out[0] = p->free[i].off;
	out[1] = p->free[i].size;
}
"#;

#[derive(Clone, Copy)]
struct Api {
    bytes: unsafe extern "C" fn() -> usize,
    slots: unsafe extern "C" fn() -> usize,
    init: unsafe extern "C" fn(*mut u64, usize, usize),
    reset: unsafe extern "C" fn(*mut u64),
    alloc: unsafe extern "C" fn(*mut u64, usize, usize) -> usize,
    free: unsafe extern "C" fn(*mut u64, usize, usize),
    stat: unsafe extern "C" fn(*const u64, *mut usize),
    block: unsafe extern "C" fn(*const u64, usize, *mut usize),
}

fn api() -> Api {
    static A: OnceLock<Api> = OnceLock::new();
    *A.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("gc_render_pool-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the scratch directory");
        let src = dir.join("wrappers.c");
        std::fs::write(&src, WRAPPERS).expect("the wrappers");
        let so = dir.join("gc_render_pool.so");
        let out = Command::new("cc")
            .env("TMPDIR", &dir)
            .args(["-std=c11", "-O1", "-shared", "-fPIC", "-Wall", "-Wextra", "-Werror"])
            .arg(format!("-I{}", root.join("driver/src/vivante").display()))
            .arg(&src)
            .arg("-o")
            .arg(&so)
            .output()
            .expect("cc runs");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let path = CString::new(so.to_str().expect("a utf-8 path")).unwrap();
        // SAFETY: a path of a library this test just built; RTLD_NOW.
        let h = unsafe { dlopen(path.as_ptr(), 2) };
        assert!(!h.is_null(), "the pool loads");
        let _ = std::fs::remove_dir_all(&dir);
        let sym = |name: &str| {
            let c = CString::new(name).unwrap();
            // SAFETY: the handle above and a NUL-terminated name.
            let p = unsafe { dlsym(h, c.as_ptr()) };
            assert!(!p.is_null(), "{name}");
            p
        };
        // SAFETY: each field's type is the C signature of its wrapper.
        unsafe {
            Api {
                bytes: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> usize>(sym("t_bytes")),
                slots: std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> usize>(sym("t_slots")),
                init: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut u64, usize, usize)>(sym("t_init")),
                reset: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut u64)>(sym("t_reset")),
                alloc: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut u64, usize, usize) -> usize>(sym(
                    "t_alloc",
                )),
                free: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut u64, usize, usize)>(sym("t_free")),
                stat: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const u64, *mut usize)>(sym("t_stat")),
                block: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const u64, usize, *mut usize)>(sym(
                    "t_block",
                )),
            }
        }
    })
}

/// Where the driver starts its pool (GC_OFF_POOL).
const BASE: usize = 0x6_0000;

/// A `struct gc_pool` of the header's own size.
struct Pool {
    mem: Vec<u64>,
    base: usize,
}

#[derive(Debug, PartialEq, Clone, Copy)]
struct Stat {
    bump: usize,
    live: usize,
    dropped: usize,
    double_frees: usize,
}

impl Pool {
    fn new(base: usize, size: usize) -> Pool {
        // SAFETY: no arguments.
        let bytes = unsafe { (api().bytes)() };
        let mut mem = vec![0u64; bytes.div_ceil(8)];
        // SAFETY: `mem` holds a whole struct gc_pool, aligned to 8.
        unsafe { (api().init)(mem.as_mut_ptr(), base, base + size) };
        Pool { mem, base }
    }
    fn alloc(&mut self, size: usize, align: usize) -> Option<usize> {
        // SAFETY: an initialised pool.
        let off = unsafe { (api().alloc)(self.mem.as_mut_ptr(), size, align) };
        self.check();
        (off != usize::MAX).then_some(off)
    }
    fn free(&mut self, off: usize, size: usize) {
        // SAFETY: an initialised pool.
        unsafe { (api().free)(self.mem.as_mut_ptr(), off, size) };
        self.check();
    }
    fn reset(&mut self) {
        // SAFETY: an initialised pool.
        unsafe { (api().reset)(self.mem.as_mut_ptr()) };
        self.check();
    }
    fn stat(&self) -> Stat {
        let mut s = [0usize; 4];
        // SAFETY: an initialised pool and the four words t_stat writes.
        unsafe { (api().stat)(self.mem.as_ptr(), s.as_mut_ptr()) };
        Stat { bump: s[0], live: s[1], dropped: s[2], double_frees: s[3] }
    }
    /// The free blocks as (offset, size), by offset.
    fn blocks(&self) -> Vec<(usize, usize)> {
        let mut v: Vec<(usize, usize)> = (0..slots())
            .map(|i| {
                let mut b = [0usize; 2];
                // SAFETY: a slot of the list and the two words t_block writes.
                unsafe { (api().block)(self.mem.as_ptr(), i, b.as_mut_ptr()) };
                (b[0], b[1])
            })
            .filter(|b| b.1 != 0)
            .collect();
        v.sort_unstable();
        v
    }
    /// The header's invariant, after every call.
    fn check(&self) {
        let s = self.stat();
        let free: usize = self.blocks().iter().map(|b| b.1).sum();
        assert_eq!(s.live + free + s.dropped, s.bump - self.base, "live + free + dropped == bump - base: {s:?}");
    }
}

fn slots() -> usize {
    // SAFETY: no arguments.
    unsafe { (api().slots)() }
}

#[test]
fn a_block_freed_between_two_free_blocks_merges_with_both() {
    let mut p = Pool::new(BASE, 1 << 20);
    let a = p.alloc(4096, 64).unwrap();
    let b = p.alloc(8192, 64).unwrap();
    let c = p.alloc(4096, 64).unwrap();
    let guard = p.alloc(64, 64).unwrap();
    p.free(a, 4096);
    p.free(c, 4096);
    assert_eq!(p.blocks(), [(a, 4096), (c, 4096)]);
    p.free(b, 8192);
    assert_eq!(p.blocks(), [(a, 16384)], "one block");
    /* and the next allocation of all of it needs no new memory */
    assert_eq!(p.alloc(16384, 64), Some(a));
    assert_eq!(p.stat().bump, guard + 64);
}

#[test]
fn a_free_block_that_ends_at_the_bump_goes_back_to_it() {
    let mut p = Pool::new(BASE, 1 << 20);
    let a = p.alloc(4096, 64).unwrap();
    let b = p.alloc(4096, 64).unwrap();
    let c = p.alloc(4096, 64).unwrap();
    p.free(b, 4096);
    p.free(c, 4096);
    assert_eq!(p.stat().bump, b, "the newest block takes the free one before it along");
    assert_eq!(p.blocks(), []);
    /* not the newest allocation of the bump, but the top of it */
    p.free(a, 4096);
    assert_eq!(p.stat(), Stat { bump: BASE, live: 0, dropped: 0, double_frees: 0 });
}

#[test]
fn the_padding_before_a_bump_allocation_can_be_allocated() {
    let mut p = Pool::new(BASE, 1 << 20);
    let a = p.alloc(64, 64).unwrap();
    let b = p.alloc(4096, 4096).unwrap();
    assert_eq!((a, b), (BASE, BASE + 4096));
    assert_eq!(p.stat().dropped, 0);
    assert_eq!(p.blocks(), [(BASE + 64, 4032)]);
    assert_eq!(p.alloc(4032, 64), Some(BASE + 64));
    assert_eq!(p.stat().bump, b + 4096);
}

#[test]
fn the_padding_before_a_reused_block_can_be_allocated() {
    let mut p = Pool::new(BASE, 1 << 20);
    p.alloc(64, 64).unwrap();
    let hole = p.alloc(3 * 4096, 64).unwrap();
    let guard = p.alloc(64, 64).unwrap();
    p.free(hole, 3 * 4096);
    /* out of the middle of the hole: padding before it, a tail after it */
    assert_eq!(p.alloc(4096, 4096), Some(BASE + 4096));
    assert_eq!(p.stat().dropped, 0);
    assert_eq!(p.blocks(), [(hole, 4032), (BASE + 8192, 4096 + 64)]);
    assert_eq!(p.alloc(4032, 64), Some(hole));
    /* and with no tail, the padding alone stays */
    assert_eq!(p.alloc(4096 + 64, 64), Some(BASE + 8192));
    assert_eq!(p.blocks(), []);
    assert_eq!(p.stat().bump, guard + 64);
}

#[test]
fn the_best_fit_is_taken() {
    let mut p = Pool::new(BASE, 1 << 20);
    let big = p.alloc(8192, 64).unwrap();
    p.alloc(64, 64).unwrap();
    let small = p.alloc(1024, 64).unwrap();
    p.alloc(64, 64).unwrap();
    p.free(big, 8192);
    p.free(small, 1024);
    assert_eq!(p.alloc(1000, 64), Some(small), "the smaller of the two that fit");
}

#[test]
fn a_double_free_is_refused_and_counted() {
    let mut p = Pool::new(BASE, 1 << 20);
    let a = p.alloc(4096, 64).unwrap();
    let b = p.alloc(4096, 64).unwrap();
    let c = p.alloc(4096, 64).unwrap();
    let d = p.alloc(4096, 64).unwrap();
    p.free(a, 4096);
    p.free(b, 4096);
    let before = p.stat();
    /* both halves of a merged block */
    p.free(a, 4096);
    p.free(b, 4096);
    assert_eq!(p.stat(), Stat { double_frees: 2, ..before });
    assert_eq!(p.blocks(), [(a, 8192)]);
    /* and blocks that went back to the bump */
    p.free(c, 4096);
    p.free(d, 4096);
    let empty = p.stat();
    assert_eq!((empty.bump, empty.live), (BASE, 0));
    p.free(c, 4096);
    p.free(d, 4096);
    assert_eq!(p.stat(), Stat { double_frees: 4, ..empty });
    /* a block from before a reset was never handed out since: ignored */
    p.alloc(4096, 64).unwrap();
    p.reset();
    p.free(a, 4096);
    assert_eq!(p.stat(), Stat { bump: BASE, live: 0, dropped: 0, double_frees: 0 });
}

#[test]
fn a_full_list_keeps_the_largest_blocks() {
    let n = slots();
    let mut p = Pool::new(BASE, 64 << 20);
    /* n + 2 blocks that cannot merge: a live one after each */
    let mut holes = Vec::new();
    for _ in 0..n + 2 {
        holes.push(p.alloc(4096, 64).unwrap());
        p.alloc(64, 64).unwrap();
    }
    let big = p.alloc(8192, 64).unwrap();
    p.alloc(64, 64).unwrap();
    for &h in &holes[..n] {
        p.free(h, 4096);
    }
    assert_eq!((p.blocks().len(), p.stat().dropped), (n, 0), "full, nothing lost");
    /* not larger than the smallest listed: the newcomer is dropped */
    p.free(holes[n], 4096);
    assert_eq!((p.blocks().len(), p.stat().dropped), (n, 4096));
    assert!(!p.blocks().iter().any(|b| b.0 == holes[n]));
    /* larger: one of the smallest makes room */
    p.free(big, 8192);
    assert_eq!((p.blocks().len(), p.stat().dropped), (n, 8192));
    assert!(p.blocks().contains(&(big, 8192)));
    /* padding has no slot either, and is the smallest */
    let bump = p.stat().bump;
    let pad = bump.next_multiple_of(4096) - bump;
    assert_ne!(pad, 0, "the case needs padding");
    p.alloc(8192, 4096).unwrap();
    assert_eq!((p.blocks().len(), p.stat().dropped), (n, 8192 + pad));
}

/// xorshift64*: the same sequence on every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        ((self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize) % n
    }
}

/// A random mix of sizes, alignments and double frees against a list of the
/// live ranges kept here.
fn random_mix(seed: u64, pool: usize, most_live: usize) {
    let mut r = Rng(seed);
    let mut p = Pool::new(BASE, pool);
    let mut live: Vec<(usize, usize)> = Vec::new();
    let (mut doubles, mut refused) = (0, 0);
    for step in 0..20_000 {
        if live.len() < most_live && r.below(100) < 52 {
            let align = 64usize << r.below(7);
            let most = if r.below(8) == 0 { 65536 } else { 6000 };
            let size = 1 + r.below(most);
            match p.alloc(size, align) {
                Some(off) => {
                    assert_eq!(off % align, 0, "seed {seed} step {step}");
                    /* the driver frees what was allocated: the rounded size */
                    live.push((off, size.next_multiple_of(align)));
                }
                None => refused += 1,
            }
        } else if !live.is_empty() {
            let (off, size) = live.swap_remove(r.below(live.len()));
            p.free(off, size);
            if r.below(16) == 0 {
                p.free(off, size);
                doubles += 1;
            }
        }
        let s = p.stat();
        assert_eq!(s.live, live.iter().map(|b| b.1).sum::<usize>(), "seed {seed} step {step}");
        assert_eq!(s.double_frees, doubles, "seed {seed} step {step}");
        assert_eq!(s.dropped, 0, "the list never filled: seed {seed} step {step}");
        /* live and free ranges together: in the pool, none overlapping */
        let free = p.blocks();
        let mut all: Vec<(usize, usize)> = live.iter().chain(&free).copied().collect();
        all.sort_unstable();
        assert!(all.iter().all(|b| b.0 >= BASE && b.0 + b.1 <= s.bump) && s.bump <= BASE + pool);
        assert!(all.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0), "overlap: seed {seed} step {step}");
        assert!(free.windows(2).all(|w| w[0].0 + w[0].1 < w[1].0), "two free blocks touch: seed {seed} step {step}");
        assert!(free.last().is_none_or(|b| b.0 + b.1 < s.bump), "a free block at the bump: seed {seed} step {step}");
    }
    assert!(doubles > 0);
    if pool < 1 << 20 {
        assert!(refused > 0, "the small pool was never exhausted: seed {seed}");
    }
    while let Some((off, size)) = live.pop() {
        p.free(off, size);
    }
    assert_eq!(p.stat(), Stat { bump: BASE, live: 0, dropped: 0, double_frees: doubles }, "all of it comes back");
}

#[test]
fn a_random_mix_keeps_the_invariant_and_overlaps_nothing() {
    for seed in [1, 24, 0x6c70_3001] {
        random_mix(seed, 64 << 20, 200);
        random_mix(seed, 512 << 10, 200);
    }
}
