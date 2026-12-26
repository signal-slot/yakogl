// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The job-manager kernel side against its register model ([`mock`]).

use super::mock::{JmGpu, BASE, G31_GPU_ID};
use super::*;
use crate::gpu::mali::mmu::{
    mmu_as, AS_COMMAND, AS_COMMAND_FLUSH_MEM, AS_COMMAND_FLUSH_PT, AS_COMMAND_LOCK, AS_COMMAND_UPDATE, AS_TRANSCFG,
};
use crate::gpu::mali::pgtable::{Table, ENTRIES, PAGE};
use crate::gpu::mali::{identify, Unsupported, GPU_COHERENCY_PROTOCOL, GPU_INT_MASK, L2_PWRON};

const MEM_BASE: u64 = 0x4800_0000;
const MEM_BYTES: usize = 1 << 20;
/// The tables' pool, the job page, the target page, in the model's memory.
const POOL_PA: u64 = MEM_BASE;
const POOL_PAGES: usize = 8;
const JOB_PA: u64 = MEM_BASE + 0x8_0000;
const TARGET_PA: u64 = MEM_BASE + 0x9_0000;
/// The GPU VAs: the first page of the VM's window, and the next.
const JOB_VA: u64 = VA_START;
const TARGET_VA: u64 = VA_START + PAGE;
const RW: Prot = Prot { write: true, exec: false, cached: true };

fn up(lag: u32) -> (JmGpu, JmProbe) {
    let g = JmGpu::g31(lag, MEM_BASE, MEM_BYTES);
    let mut p = JmProbe::default();
    assert_eq!(probe(&g, BASE, &mut |_| {}, &mut p), Ok(JmModel::G31));
    (g, p)
}

/// The pool's pages as the GPU reads them (little-endian descriptors).
fn bytes_of(pages: &[Table]) -> Vec<u8> {
    pages.iter().flat_map(|t| t.iter().flat_map(|d| d.to_le_bytes())).collect()
}

/// Tables of `format` in a pool at [`POOL_PA`] with `maps`, copied into the
/// model's memory; the space's configuration.
fn tables_of(format: PtFormat, g: &JmGpu, id: &JmIdent, maps: &[(u64, u64, u64, Prot)]) -> AsConfig {
    let mut pool = vec![[0u64; ENTRIES]; POOL_PAGES];
    let mut t = format.tables(&mut pool, POOL_PA, id.mmu_features).unwrap();
    for &(va, pa, size, prot) in maps {
        map(&mut t, va, pa, size, prot).unwrap();
    }
    let used = t.used();
    g.load(POOL_PA, &bytes_of(&pool[..used]));
    AsConfig::new(format, POOL_PA).unwrap()
}

fn tables(g: &JmGpu, id: &JmIdent, maps: &[(u64, u64, u64, Prot)]) -> AsConfig {
    tables_of(PtFormat::default(), g, id, maps)
}

fn job_at(g: &JmGpu, pa: u64, bytes: &[u8]) {
    g.load(pa, bytes);
}

#[test]
fn the_g31_is_taken_and_the_csf_side_still_refuses_it() {
    assert_eq!(identify_jm(G31_GPU_ID), Ok(JmModel::G31));
    assert_eq!(JmModel::G31.name(), "Mali-G31");
    // another status or revision of the same product is the same model
    assert_eq!(identify_jm(0x7093_0010), Ok(JmModel::G31));
    // the G52 (arch 7 product 2) and the G71 (arch 6) have no rows here
    assert_eq!(identify_jm(0x7212_0000), Err(JmUnsupported::Product { arch: 7, product: 2 }));
    assert_eq!(identify_jm(0x6000_0000), Err(JmUnsupported::Product { arch: 6, product: 0 }));
    assert_eq!(identify_jm(crate::gpu::mali::G610_GPU_ID), Err(JmUnsupported::Csf(10)));
    // the CSF path is unchanged: arch 7 is a job-manager GPU it refuses
    assert_eq!(identify(G31_GPU_ID), Err(Unsupported::Arch(7)));
}

#[test]
fn the_g31_quirks_are_panfrost_s_for_its_features_and_issues() {
    let q = JmModel::G31.quirks();
    assert_eq!(q.shader_config, Some(1 << 17));
    assert_eq!((q.tiler_config_or, q.jm_config), (0, None));
    assert!(q.flush_reduction && q.chain_disambiguation && !q.start_mmu);
    // slot 1 in AS 0: priority 8, clean+invalidate at both ends, flush
    // reduction
    assert_eq!(js_config(0, false, &q), 0x0008_7300);
    assert_eq!(js_config(2, true, &q), 0x0008_7b02);
}

#[test]
fn bring_up_resets_sets_the_quirks_and_powers_l2_then_shaders_then_tiler() {
    let (g, p) = up(3);
    assert_eq!(p.ident.gpu_id, G31_GPU_ID);
    assert_eq!(p.ident_after_reset.mmu_shape(), Some(Shape { va_bits: 33, pa_bits: 40 }));
    assert_eq!((p.ident.js_present, p.ident.thread_max_threads, p.ident.thread_features), (7, 512, 0x0a04_4000));
    assert_eq!(
        (p.ident.shader_present, p.ident.tiler_present, p.ident.l2_present, p.ident.stack_present),
        (1, 1, 1, 1)
    );
    assert_eq!(p.ident.js_features, [0x20e, 0x4fe, 0x7e]);
    assert_eq!(p.reset.soft.map(|r| r.waited_us), Some(30), "three polls of 10 µs");
    assert_eq!(p.reset.hard, None);
    assert_eq!(
        p.quirks,
        QuirksDone { shader_config: Some(1 << 17), tiler_config_read: 0x10, tiler_config: 0x10, jm_config: None }
    );
    assert_eq!((p.power.l2.ready, p.power.shader.ready, p.power.tiler.ready), (1, 1, 1));
    assert_eq!(
        g.sequence(),
        vec![
            (GPU_INT_MASK, 0),
            (crate::gpu::mali::GPU_CMD, CMD_SOFT_RESET),
            (GPU_SHADER_CONFIG, 1 << 17),
            (GPU_TILER_CONFIG, 0x10),
            (L2_PWRON, 1),
            (L2_PWRON + 4, 0),
            (SHADER_PWRON, 1),
            (SHADER_PWRON + 4, 0),
            (TILER_PWRON, 1),
            (TILER_PWRON + 4, 0),
            (JOB_INT_MASK, 0),
            (MMU_INT_MASK, 0),
        ]
    );
    // no coherency protocol and no JM_CONFIG on this GPU
    assert!(g.writes.borrow().iter().all(|w| w.0 != GPU_COHERENCY_PROTOCOL && w.0 != GPU_JM_CONFIG));
}

#[test]
fn another_gpu_is_refused_before_any_write() {
    let g = JmGpu::g31(0, MEM_BASE, 4096);
    g.regs.borrow_mut().insert(crate::gpu::mali::GPU_ID, crate::gpu::mali::G610_GPU_ID);
    let mut p = JmProbe::default();
    assert_eq!(probe(&g, BASE, &mut |_| {}, &mut p), Err(JmStop::Unsupported(JmUnsupported::Csf(10))));
    assert!(g.writes.borrow().is_empty());
}

#[test]
fn a_soft_reset_that_never_completes_falls_back_to_the_hard_reset() {
    let mut g = JmGpu::g31(2, MEM_BASE, 4096);
    g.soft_reset_hangs = true;
    let mut slept = 0u32;
    let r = soft_reset(&g, BASE, &mut |us| slept += us).unwrap();
    assert_eq!(r.soft, None);
    assert_eq!(r.hard.map(|h| h.waited_us), Some(200), "two polls of 100 µs");
    // panfrost's 10 ms of 10 µs polls, then the hard reset's two
    assert_eq!(slept, 10_010 + 200);
    let cmds: Vec<u32> = g.writes.borrow().iter().filter(|w| w.0 == crate::gpu::mali::GPU_CMD).map(|w| w.1).collect();
    assert_eq!(cmds, [CMD_SOFT_RESET, CMD_HARD_RESET]);
}

#[test]
fn the_address_space_is_enabled_with_as_commands_and_no_gpu_cache_flush() {
    let (g, p) = up(2);
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW)]);
    // panfrost's words for the H616: the legacy mode, a table read through
    // the inner cache, io-pgtable's Mali attributes
    assert_eq!(cfg, AsConfig { transtab: POOL_PA | 7, memattr: 0x88_8d88, transcfg: 0 });
    let before = g.writes.borrow().len();
    let e = as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    assert_eq!(e.flush.lockaddr, 63, "the whole VA");
    assert_eq!(*g.as_log.borrow(), [(0, AS_COMMAND_LOCK), (0, AS_COMMAND_FLUSH_MEM), (0, AS_COMMAND_UPDATE)]);
    assert_eq!(g.latched(0), Some((cfg.transtab, cfg.memattr, cfg.transcfg)));
    // the mock fails any GPU_CMD but a reset; none was written here
    assert!(g.writes.borrow()[before..].iter().all(|w| w.0 != crate::gpu::mali::GPU_CMD));
    // a change of the tables: FLUSH_PT over its range
    flush_range(&g, BASE, 0, TARGET_VA, PAGE, &mut |_| {}).unwrap();
    assert_eq!(g.as_log.borrow()[3..], [(0, AS_COMMAND_LOCK), (0, AS_COMMAND_FLUSH_PT)]);
}

#[test]
fn the_window_and_the_format_are_checked_before_anything_is_written() {
    let mut pool = vec![[0u64; ENTRIES]; 4];
    let mut t = PtFormat::MaliLpae.tables(&mut pool, POOL_PA, 0x2821).unwrap();
    assert_eq!(t.shape(), Shape { va_bits: 48, pa_bits: 40 }, "four levels whatever the GPU's 33 VA bits");
    assert_eq!(map(&mut t, VA_START - PAGE, JOB_PA, PAGE, RW), Err(AsRefusal::OutsideWindow));
    assert_eq!(map(&mut t, VA_END - PAGE, JOB_PA, 2 * PAGE, RW), Err(AsRefusal::OutsideWindow));
    assert_eq!(t.used(), 1);
    assert_eq!(map(&mut t, VA_END - PAGE, JOB_PA, PAGE, RW), Ok(()));
    for f in [PtFormat::MaliLpae, PtFormat::Aarch64_4k] {
        assert_eq!(AsConfig::new(f, POOL_PA + 16), Err(AsRefusal::RootUnaligned));
        assert_eq!(f.tables(&mut pool, POOL_PA, 0).err(), Some(AsRefusal::Features));
    }
}

/// kbase's configuration of a job-manager GPU: the same job through AArch64
/// tables, four levels, no input size in `AS_TRANSCFG`.
#[test]
fn the_aarch64_format_runs_the_job_too() {
    let (g, p) = up(1);
    let maps = [(JOB_VA, JOB_PA, PAGE, RW), (TARGET_VA, TARGET_PA, PAGE, RW)];
    let cfg = tables_of(PtFormat::Aarch64_4k, &g, &p.ident, &maps);
    assert_eq!(cfg, AsConfig { transtab: POOL_PA, memattr: 0x4c4c_4c4c_8c4c_8f4c, transcfg: 0x4200_0006 });
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    let mut job = [0u8; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut job, 1, 0, TARGET_VA, 9);
    job_at(&g, JOB_PA, &job);
    run_kick(&g, BASE, 0, Kick { vertex_tiler: JOB_VA, fragment: 0 }, 1, &JmModel::G31.quirks(), &mut |_| {}).unwrap();
    assert_eq!(g.peek(TARGET_PA, 8), 9u64.to_le_bytes());
    // tables of one format under the other's configuration do not walk
    let lpae = AsConfig::new(PtFormat::MaliLpae, POOL_PA).unwrap();
    as_enable(&g, BASE, 0, &lpae, &mut |_| {}).unwrap();
    job_at(&g, JOB_PA, &job);
    let f = run_kick(&g, BASE, 0, Kick { vertex_tiler: JOB_VA, fragment: 0 }, 1, &JmModel::G31.quirks(), &mut |_| {})
        .unwrap_err();
    assert_eq!((f.mmu_status & 0xff, f.mmu_address), (0xc3, JOB_VA));
}

#[test]
fn a_write_value_job_writes_its_value_through_the_mapping() {
    let (g, p) = up(2);
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW), (TARGET_VA, TARGET_PA, PAGE, RW)]);
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    let mut job = [0u8; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut job, 1, 0, TARGET_VA + 0x40, 0x1234_5678_9abc_def0);
    job_at(&g, JOB_PA, &job);
    let q = JmModel::G31.quirks();
    let s = submit(
        &g,
        BASE,
        &SlotJob { slot: SLOT_VERTEX_TILER, head: JOB_VA, affinity: 1, as_nr: 0, chain_flag: false },
        &q,
    )
    .unwrap();
    assert_eq!(s.config, 0x0008_7300);
    let d = wait(&g, BASE, SLOT_VERTEX_TILER, 0, JOB_WAIT_US, &mut |_| {}).unwrap();
    assert_eq!(d.js_status, EXCEPTION_DONE);
    assert_eq!(g.peek(TARGET_PA + 0x40, 8), 0x1234_5678_9abc_def0u64.to_le_bytes());
    // the header's exception status is DONE
    assert_eq!(g.peek(JOB_PA, 4), EXCEPTION_DONE.to_le_bytes());
    // nothing else of the target page moved
    assert!(g.peek(TARGET_PA, 0x40).iter().all(|&b| b == 0));
    assert_eq!(*g.ran.borrow(), [(SLOT_VERTEX_TILER, JOB_VA, JOB_TYPE_WRITE_VALUE)]);
    // the submit's words, in panfrost's order
    let slot = js(SLOT_VERTEX_TILER);
    let seq: Vec<(usize, u32)> = g.sequence().into_iter().filter(|w| (slot..slot + 0x80).contains(&w.0)).collect();
    assert_eq!(
        seq,
        [
            (slot + JS_HEAD_NEXT, JOB_VA as u32),
            (slot + JS_HEAD_NEXT + 4, 0),
            (slot + JS_AFFINITY_NEXT, 1),
            (slot + JS_AFFINITY_NEXT + 4, 0),
            (slot + JS_CONFIG_NEXT, 0x0008_7300),
            (slot + JS_FLUSH_ID_NEXT, 0),
            (slot + JS_COMMAND_NEXT, JS_COMMAND_START),
        ]
    );
}

/// A mapping to the wrong page is caught: the value lands where the tables
/// say, not where the test meant.
#[test]
fn the_job_runs_through_the_tables_built_not_an_identity() {
    let (g, p) = up(0);
    // the target VA mapped to the job page's neighbour, not TARGET_PA
    let other = TARGET_PA + PAGE;
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW), (TARGET_VA, other, PAGE, RW)]);
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    let mut job = [0u8; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut job, 1, 0, TARGET_VA, 7);
    job_at(&g, JOB_PA, &job);
    run_kick(&g, BASE, 0, Kick { vertex_tiler: JOB_VA, fragment: 0 }, 1, &JmModel::G31.quirks(), &mut |_| {}).unwrap();
    assert_eq!(g.peek(TARGET_PA, 8), [0; 8]);
    assert_eq!(g.peek(other, 8), 7u64.to_le_bytes());
}

#[test]
fn a_faulting_job_is_reported_and_the_slot_runs_again_after_a_remap() {
    let (g, p) = up(2);
    let q = JmModel::G31.quirks();
    // the target page is not mapped
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW)]);
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    let mut job = [0u8; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut job, 1, 0, TARGET_VA, 42);
    job_at(&g, JOB_PA, &job);
    let f = run_kick(&g, BASE, 0, Kick { vertex_tiler: JOB_VA, fragment: 0 }, 1, &q, &mut |_| {}).unwrap_err();
    // a translation fault at level 3 (the job page's last-level table
    // holds the target's entry, invalid), a write; the slot's error carries it
    assert_eq!(f.mmu_status, 0x3c3);
    assert_eq!(f.mmu_address, TARGET_VA);
    assert_eq!(f.mmu_raw, 1);
    assert_eq!((f.slot, f.exception(), f.head, f.tail), (SLOT_VERTEX_TILER, 0xc3, JOB_VA, JOB_VA));
    assert!(f.as_disabled && f.as_disable_refused.is_none() && !f.timed_out);
    assert_eq!(g.latched(0), None, "the space was disabled");
    assert_eq!(g.read32(BASE + JOB_INT_RAWSTAT) & 0x3_0003, 0, "the slot's bits are cleared");
    assert_eq!(g.read32(BASE + MMU_INT_RAWSTAT), 0);
    let a0 = mmu_as(0);
    assert!(g.writes.borrow().contains(&(a0 + AS_TRANSCFG, 1)), "ADRMODE_UNMAPPED written");
    // the slot recovers: the target mapped, the space enabled again, the
    // same job run
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW), (TARGET_VA, TARGET_PA, PAGE, RW)]);
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    job_at(&g, JOB_PA, &job);
    run_kick(&g, BASE, 0, Kick { vertex_tiler: JOB_VA, fragment: 0 }, 1, &q, &mut |_| {}).unwrap();
    assert_eq!(g.peek(TARGET_PA, 8), 42u64.to_le_bytes());
    assert!(g.writes.borrow().iter().filter(|w| w.0 == a0 + AS_COMMAND).count() >= 9);
}

#[test]
fn a_read_only_target_is_a_permission_fault() {
    let (g, p) = up(1);
    let ro = Prot { write: false, exec: false, cached: true };
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW), (TARGET_VA, TARGET_PA, PAGE, ro)]);
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    let mut job = [0u8; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut job, 1, 0, TARGET_VA, 1);
    job_at(&g, JOB_PA, &job);
    let f = run_kick(&g, BASE, 0, Kick { vertex_tiler: JOB_VA, fragment: 0 }, 1, &JmModel::G31.quirks(), &mut |_| {})
        .unwrap_err();
    assert_eq!((f.mmu_status, f.exception()), (0x3cb, 0xcb));
    assert_eq!(g.peek(TARGET_PA, 8), [0; 8]);
}

#[test]
fn a_frame_runs_vertex_tiler_on_slot_1_then_fragment_on_slot_0() {
    let (g, p) = up(2);
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW)]);
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    // a vertex job then a tiler job on one chain; a fragment job
    let mut page = [0u8; 256];
    job_header(&mut page[0..], JOB_TYPE_VERTEX, 1, JOB_VA + 64);
    job_header(&mut page[64..], JOB_TYPE_TILER, 2, 0);
    job_header(&mut page[128..], JOB_TYPE_FRAGMENT, 1, 0);
    job_at(&g, JOB_PA, &page);
    let kick = Kick { vertex_tiler: JOB_VA, fragment: JOB_VA + 128 };
    let d = run_kick(&g, BASE, 0, kick, 1, &JmModel::G31.quirks(), &mut |_| {}).unwrap();
    assert!(d.vertex_tiler.is_some() && d.fragment.is_some());
    assert_eq!(
        *g.ran.borrow(),
        [
            (SLOT_VERTEX_TILER, JOB_VA, JOB_TYPE_VERTEX),
            (SLOT_VERTEX_TILER, JOB_VA + 64, JOB_TYPE_TILER),
            (SLOT_FRAGMENT, JOB_VA + 128, JOB_TYPE_FRAGMENT),
        ]
    );
    // slot 0 is written only after slot 1's done bit was seen and cleared
    let w = g.writes.borrow();
    let done1 = w.iter().position(|x| *x == (JOB_INT_CLEAR, job_int_done(SLOT_VERTEX_TILER))).unwrap();
    let first0 = w.iter().position(|x| (js(0)..js(0) + 0x80).contains(&x.0)).unwrap();
    let start1 = w.iter().position(|x| *x == (js(1) + JS_COMMAND_NEXT, JS_COMMAND_START)).unwrap();
    assert!(start1 < done1 && done1 < first0);
    drop(w);
    // either chain alone
    g.ran.borrow_mut().clear();
    run_kick(&g, BASE, 0, Kick { vertex_tiler: 0, fragment: JOB_VA + 128 }, 1, &JmModel::G31.quirks(), &mut |_| {})
        .unwrap();
    assert_eq!(*g.ran.borrow(), [(SLOT_FRAGMENT, JOB_VA + 128, JOB_TYPE_FRAGMENT)]);
}

#[test]
fn a_chain_that_never_ends_is_hard_stopped_and_its_space_disabled() {
    let (mut g, p) = up(1);
    let cfg = tables(&g, &p.ident, &[(JOB_VA, JOB_PA, PAGE, RW)]);
    as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
    g.hang = true;
    let q = JmModel::G31.quirks();
    submit(&g, BASE, &SlotJob { slot: SLOT_FRAGMENT, head: JOB_VA, affinity: 1, as_nr: 0, chain_flag: false }, &q)
        .unwrap();
    let f = wait(&g, BASE, SLOT_FRAGMENT, 0, 100, &mut |_| {}).unwrap_err();
    assert!(f.timed_out && f.as_disabled);
    assert_eq!(f.exception(), EXCEPTION_TERMINATED);
    let w = g.writes.borrow();
    let s = js(SLOT_FRAGMENT);
    let nop = w.iter().position(|x| *x == (s + JS_COMMAND_NEXT, JS_COMMAND_NOP)).unwrap();
    let stop = w.iter().position(|x| *x == (s + JS_COMMAND, JS_COMMAND_HARD_STOP)).unwrap();
    assert!(nop < stop);
    drop(w);
    // a busy next-command register refuses a submit with nothing written
    g.regs.borrow_mut().insert(s + JS_COMMAND_NEXT, 1);
    let n = g.writes.borrow().len();
    let e = submit(&g, BASE, &SlotJob { slot: SLOT_FRAGMENT, head: JOB_VA, ..SlotJob::default() }, &q).unwrap_err();
    assert_eq!(e.busy, Some(1));
    assert_eq!(g.writes.borrow().len(), n);
}

#[test]
fn the_job_headers_are_v7_xml_s_layout() {
    let mut j = [0xffu8; WRITE_VALUE_JOB_BYTES];
    write_value_job(&mut j, 3, 0x1122_3344_5566_7788, 0x0200_1000, 0xdead_beef);
    let w = |i: usize| u32::from_le_bytes(j[4 * i..4 * i + 4].try_into().unwrap());
    // exception status, first incomplete task, fault pointer: 0
    assert_eq!([w(0), w(1), w(2), w(3)], [0; 4]);
    // is 64b, type 2, index 3
    assert_eq!(w(4), 1 | 2 << 1 | 3 << 16);
    assert_eq!(w(5), 0);
    assert_eq!((w(6), w(7)), (0x5566_7788, 0x1122_3344));
    assert_eq!((w(8), w(9), w(10), w(11)), (0x0200_1000, 0, 7, 0));
    assert_eq!((w(12), w(13)), (0xdead_beef, 0));
}

/// A chain that never ends, a space with a chain waiting on its fault, and a
/// GPU that only takes the hard reset: each is left stopped, unmapped and
/// reset, in bounded time.
#[test]
fn quiesce_leaves_no_job_and_no_space() {
    for soft_reset_hangs in [false, true] {
        let (mut g, p) = up(2);
        let cfg = tables(&g, &p.ident_after_reset, &[(JOB_VA, JOB_PA, PAGE, RW)]);
        as_enable(&g, BASE, 0, &cfg, &mut |_| {}).unwrap();
        g.hang = true;
        g.soft_reset_hangs = soft_reset_hangs;
        let job = SlotJob { slot: SLOT_VERTEX_TILER, head: JOB_VA, affinity: 1, as_nr: 0, chain_flag: false };
        submit(&g, BASE, &job, &JmModel::G31.quirks()).unwrap();
        let mut us = 0;
        let q = quiesce(&g, BASE, 0, &mut |d| us += d);
        assert_eq!((q.js_before, q.js_after, q.as_stuck, q.reset_refused), (1 << SLOT_VERTEX_TILER, 0, None, None));
        assert_eq!(g.latched(0), None);
        assert_eq!(g.regs.borrow()[&crate::gpu::mali::L2_READY], 0);
        assert!(us < 40_000, "{us} us");
    }
    // nothing started: the same sequence, nothing to stop
    let (g, _) = up(0);
    assert_eq!(quiesce(&g, BASE, 0, &mut |_| {}), Quiesced::default());
}
