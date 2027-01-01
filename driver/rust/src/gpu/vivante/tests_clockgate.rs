// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of the module clock-gating workaround `hw::init_with` applies
//! on model 0x7000 revisions 0x6202 and 0x6203 as Linux's etnaviv does
//! (`etnaviv_gpu.c`, v6.12 :645-655), and not on 0x6204; of the two
//! default-off gating diagnostics for 0x6203 (`hw::HwOptions::rev6203_gating`,
//! issue #36745) and the one for 0x6204 (`hw::HwOptions::rev6204_gpipe_cg_off`,
//! the same hang on the i.MX8MP); and of the stall dump's line on where the
//! front end is.

use super::c_golden as golden;
use super::regs::*;
use super::*;
use crate::env::YdEnv;
use crate::model::{Model, TestEnv, GC};
use core::ffi::c_void;

const TX: u32 = 0x80;
const SE_RA: u32 = 0x60;

/// PM_POWER_CONTROLS and PM_MODULE_CONTROLS as `init_with` leaves them.
fn init_regs(rev: u32) -> (u32, u32) {
    let m = Model::new();
    m.poke(GC, 0x20, 0x7000);
    m.poke(GC, 0x24, rev);
    let regs = m.base(GC);
    let opts = hw::HwOptions { clock_gate_part: Some(hw::part_of(&m, regs)), ..Default::default() };
    hw::init_with(&m, regs, &TestEnv::default(), opts);
    (m.peek(GC, VIVS_PM_POWER_CONTROLS), m.peek(GC, VIVS_PM_MODULE_CONTROLS))
}

#[test]
fn rev_6203_disables_tx_gating_and_keeps_module_gating_on() {
    let (ppc, pmc) = init_regs(0x6203);
    assert_eq!(ppc & 1, 1);
    assert_eq!(pmc & TX, TX);
    assert_eq!(pmc & SE_RA, 0);
    assert_eq!(pmc & 0x3_0000, 0x3_0000);
}

#[test]
fn rev_6202_disables_tx_se_and_ra_gating() {
    let (ppc, pmc) = init_regs(0x6202);
    assert_eq!(ppc & 1, 1);
    assert_eq!(pmc & (TX | SE_RA), TX | SE_RA);
}

#[test]
fn rev_6204_gets_no_workaround() {
    let (ppc, pmc) = init_regs(0x6204);
    assert_eq!(ppc & 1, 1);
    assert_eq!(pmc, 0x3_0000);
}

/* ---- the gating diagnostics (hw::HwOptions::rev6203_gating) ---- */

const GPIPE: u32 = 0x0040_0000;
const NANO: (u32, u32) = (0x7000, 0x6203);
const PLUS: (u32, u32) = (0x7000, 0x6204);
const ST: (u32, u32) = (0x8000, 0x6205);

const GPIPE_CG_OFF: hw::Rev6203Gating = hw::Rev6203Gating { gpipe_cg_off: true, module_cg_off: false };
const MODULE_CG_OFF: hw::Rev6203Gating = hw::Rev6203Gating { gpipe_cg_off: false, module_cg_off: true };
const BOTH: hw::Rev6203Gating = hw::Rev6203Gating { gpipe_cg_off: true, module_cg_off: true };

/// A register model that reads as `part`.
fn model_of(part: (u32, u32)) -> Model {
    let m = Model::new();
    m.poke(GC, VIVS_HI_CHIP_MODEL, part.0);
    m.poke(GC, VIVS_HI_CHIP_REV, part.1);
    m
}

fn init_as_the_shim(m: &Model, gating: hw::Rev6203Gating) {
    let regs = m.base(GC);
    let opts =
        hw::HwOptions { clock_gate_part: Some(hw::part_of(m, regs)), rev6203_gating: gating, ..Default::default() };
    hw::init_with(m, regs, &TestEnv::default(), opts);
}

/// Every register write of one init, in order.
fn init_writes(part: (u32, u32), gating: hw::Rev6203Gating) -> Vec<(u32, u32)> {
    let m = model_of(part);
    // as the reset leaves it, which the record follows
    m.poke(GC, VIVS_PM_PULSE_EATER, hw::PULSE_EATER_RESET | VIVS_PM_PULSE_EATER_DISABLE);
    m.clear_log();
    init_as_the_shim(&m, gating);
    m.writes().iter().map(|w| (w.1, w.2)).collect()
}

/// The init writes recorded from the C kernel side, 0x104 with the bits
/// `pmc` the part's etnaviv workaround adds: what the init wrote before the
/// diagnostics existed.
fn recorded_writes(pmc: u32) -> Vec<(u32, u32)> {
    golden::HW_INIT
        .iter()
        .filter(|a| a.0 == b'W')
        .map(|a| (a.1, if a.1 == VIVS_PM_MODULE_CONTROLS { a.2 | pmc } else { a.2 }))
        .collect()
}

#[test]
fn with_both_diagnostics_off_every_part_gets_the_writes_it_always_got() {
    let off = hw::HwOptions::default().rev6203_gating;
    for (part, pmc) in [(NANO, TX), (PLUS, 0), (ST, 0)] {
        let want = recorded_writes(pmc);
        assert!(want.contains(&(VIVS_PM_MODULE_CONTROLS, 0x3_0000 | pmc)), "{want:x?}");
        assert_eq!(init_writes(part, off), want, "{part:x?}");
    }
}

#[test]
fn the_diagnostics_change_their_one_register_on_0x6203_only() {
    let changed = |gating: hw::Rev6203Gating| -> Vec<(u32, u32)> {
        recorded_writes(TX)
            .into_iter()
            .map(|(o, v)| match o {
                VIVS_PM_MODULE_CONTROLS if gating.gpipe_cg_off => (o, v | GPIPE),
                VIVS_PM_POWER_CONTROLS if gating.module_cg_off => (o, v & !1),
                _ => (o, v),
            })
            .collect()
    };
    for gating in [GPIPE_CG_OFF, MODULE_CG_OFF, BOTH] {
        assert_eq!(init_writes(NANO, gating), changed(gating), "{gating:?}");
        assert_ne!(init_writes(NANO, gating), recorded_writes(TX), "{gating:?}");
        for part in [PLUS, ST, (0x7000, 0x6202), (0x8000, 0x6203)] {
            assert_eq!(init_writes(part, gating), init_writes(part, Default::default()), "{part:x?} {gating:?}");
        }
    }
}

/// The reset and init of a recovery and of a power cycle, twice over. The
/// core reset gives the two registers their reset values back (the model
/// keeps them, so the test does it), POWER_CONTROLS with bit 0 set as the
/// worst case.
#[test]
fn the_diagnostics_hold_after_a_reset_and_re_init() {
    for (gating, gpipe, mlcg) in [(GPIPE_CG_OFF, GPIPE, 1), (MODULE_CG_OFF, 0, 0), (BOTH, GPIPE, 0)] {
        let m = model_of(NANO);
        let regs = m.base(GC);
        let id = GcIdentity { model: NANO.0, revision: NANO.1, ..Default::default() };
        for round in 0..3 {
            hw::reset_with(&m, regs, &TestEnv::default(), &id, hw::HwOptions::default()).unwrap();
            m.poke(GC, VIVS_PM_POWER_CONTROLS, 0x0014_0021);
            m.poke(GC, VIVS_PM_MODULE_CONTROLS, 0);
            init_as_the_shim(&m, gating);
            assert_eq!(m.peek(GC, VIVS_PM_POWER_CONTROLS), 0x0014_0020 | mlcg, "{gating:?} round {round}");
            assert_eq!(m.peek(GC, VIVS_PM_MODULE_CONTROLS), 0x3_0000 | TX | gpipe, "{gating:?} round {round}");
        }
    }
}

/* ---- the i.MX8MP's GPIPE diagnostic (hw::HwOptions::rev6204_gpipe_cg_off) ---- */

fn init_with_6204(m: &Model, on: bool) {
    let regs = m.base(GC);
    let opts =
        hw::HwOptions { clock_gate_part: Some(hw::part_of(m, regs)), rev6204_gpipe_cg_off: on, ..Default::default() };
    hw::init_with(m, regs, &TestEnv::default(), opts);
}

fn writes_6204(part: (u32, u32), on: bool) -> Vec<(u32, u32)> {
    let m = model_of(part);
    m.poke(GC, VIVS_PM_PULSE_EATER, hw::PULSE_EATER_RESET | VIVS_PM_PULSE_EATER_DISABLE);
    m.clear_log();
    init_with_6204(&m, on);
    m.writes().iter().map(|w| (w.1, w.2)).collect()
}

#[test]
fn the_6204_diagnostic_sets_gpipe_in_0x104_on_0x6204_only() {
    // off is the default, and gives the recorded writes
    const { assert!(GPIPE == hw::VIVS_PM_MODULE_CONTROLS_DISABLE_MODULE_CLOCK_GATING_GPIPE) };
    assert!(!hw::HwOptions::default().rev6204_gpipe_cg_off);
    assert_eq!(writes_6204(PLUS, false), recorded_writes(0));
    // on: 0x104 alone gains bit 22; module clock gating stays on
    let want: Vec<(u32, u32)> = recorded_writes(0)
        .into_iter()
        .map(|(o, v)| if o == VIVS_PM_MODULE_CONTROLS { (o, v | GPIPE) } else { (o, v) })
        .collect();
    assert_ne!(want, recorded_writes(0));
    assert_eq!(writes_6204(PLUS, true), want);
    for part in [NANO, ST, (0x7000, 0x6202), (0x8000, 0x6204)] {
        assert_eq!(writes_6204(part, true), writes_6204(part, false), "{part:x?}");
    }
}

/// As [`the_diagnostics_hold_after_a_reset_and_re_init`], for 0x6204.
#[test]
fn the_6204_diagnostic_holds_after_a_reset_and_re_init() {
    let m = model_of(PLUS);
    let regs = m.base(GC);
    let id = GcIdentity { model: PLUS.0, revision: PLUS.1, ..Default::default() };
    for round in 0..3 {
        hw::reset_with(&m, regs, &TestEnv::default(), &id, hw::HwOptions::default()).unwrap();
        m.poke(GC, VIVS_PM_POWER_CONTROLS, 0x0014_0021);
        m.poke(GC, VIVS_PM_MODULE_CONTROLS, 0);
        init_with_6204(&m, true);
        assert_eq!(m.peek(GC, VIVS_PM_POWER_CONTROLS), 0x0014_0021, "round {round}");
        assert_eq!(m.peek(GC, VIVS_PM_MODULE_CONTROLS), 0x3_0000 | GPIPE, "round {round}");
    }
}

extern "C" fn nop_us(_: *mut c_void, _: u32) {}
extern "C" fn nop_log(_: *mut c_void, _: u32, _: *const u8, _: usize) {}
extern "C" fn nop_i2c_w(_: *mut c_void, _: u32, _: *const u8, _: usize) -> i32 {
    -1
}
extern "C" fn nop_i2c_wr(_: *mut c_void, _: u32, _: *const u8, _: usize, _: *mut u8, _: usize) -> i32 {
    -1
}
extern "C" fn nop_gpio(_: *mut c_void, _: u32, _: u32) -> i32 {
    -1
}

/// The path from C: one `yd_gc_rev6203_gating` or `yd_gc_rev6204_gpipe_cg_off`
/// (the board's power-on), then `yd_gc_hw_init` again and again (bring-up,
/// recovery, power cycle), on a register block in memory. The only test that
/// calls the setters, whose state is global.
#[cfg(not(target_arch = "aarch64"))]
#[test]
fn one_call_from_the_board_layer_holds_for_every_later_hw_init() {
    use crate::ffi::{yd_gc_hw_init, yd_gc_rev6203_gating, yd_gc_rev6204_gpipe_cg_off};
    let env = YdEnv {
        ctx: core::ptr::null_mut(),
        busy_wait_us: nop_us,
        sleep_ms: nop_us,
        log: nop_log,
        i2c_write: nop_i2c_w,
        i2c_write_read: nop_i2c_wr,
        gpio_set: nop_gpio,
    };
    let run = |part: (u32, u32)| -> (u32, u32) {
        let mut block = vec![0u32; 0x1000 / 4];
        block[VIVS_HI_CHIP_MODEL as usize / 4] = part.0;
        block[VIVS_HI_CHIP_REV as usize / 4] = part.1;
        block[VIVS_PM_POWER_CONTROLS as usize / 4] = 0x0014_0021;
        let mut c = GcCore::new(block.as_mut_ptr() as usize, core::ptr::null_mut(), 0, 0);
        // SAFETY: `regs` is the block above, which outlives the call; `env` is valid.
        assert_eq!(unsafe { yd_gc_hw_init(&mut c, &env) }, 0);
        // SAFETY: inside the block the call wrote through its address.
        let at = |o: u32| unsafe { core::ptr::read_volatile((c.regs + o as usize) as *const u32) };
        (at(VIVS_PM_POWER_CONTROLS), at(VIVS_PM_MODULE_CONTROLS))
    };
    let before = (0x0014_0021, 0x3_0000 | TX);
    assert_eq!(run(NANO), before, "off until a board calls");
    for (gpipe, module, want) in
        [(true, false, (0x0014_0021, before.1 | GPIPE)), (false, true, (0x0014_0020, before.1)), (false, false, before)]
    {
        yd_gc_rev6203_gating(gpipe, module);
        for init in 0..3 {
            assert_eq!(run(NANO), want, "init {init}");
            assert_eq!(run(PLUS), (0x0014_0021, 0x3_0000), "init {init}");
        }
    }
    // 0x6204's own call (the Nano's is off again here): 0x6203 and the ST
    // part are not touched by it
    let st = run(ST);
    for (on, pmc) in [(true, 0x3_0000 | GPIPE), (false, 0x3_0000)] {
        yd_gc_rev6204_gpipe_cg_off(on);
        for init in 0..3 {
            assert_eq!(run(PLUS), (0x0014_0021, pmc), "init {init}");
            assert_eq!(run(NANO), before, "init {init}");
            assert_eq!(run(ST), st, "init {init}");
        }
    }
}

/* ---- the stall dump's ring line ---- */

const PHYS: u64 = 0x8000_0000;

/// A ring after `submits` submits, and the ring word of the WAIT each submit
/// was linked from (turned into a LINK by it).
fn ring_after(submits: u32, mem: &mut [u64], m: &Model) -> (GcCore, Vec<u32>) {
    let e = TestEnv::default();
    let mut c = GcCore::new(m.base(GC), mem.as_mut_ptr().cast(), PHYS, mem.len() * 8);
    cmdbuf::ring_init(&mut c, m, &e, 600_000_000);
    let s = GcSubmit { cmd_gpu: PHYS as u32 + OFF_POOL as u32, cmd_bytes: 64, flags: 0 };
    let mut waits = Vec::new();
    for _ in 0..submits {
        waits.push(c.wait_pos);
        cmdbuf::ring_submit(&mut c, &e, &s, 0, 1, 600_000_000).unwrap();
    }
    (c, waits)
}

/// The dump's lines with the front end's DMA address at `dma`.
fn dump(c: &GcCore, m: &Model, dma: u32) -> Vec<String> {
    let e = TestEnv::default();
    m.poke(GC, VIVS_FE_DMA_ADDRESS, dma);
    m.clear_log();
    cmdbuf::ring_dump(c, m, &e);
    assert!(m.writes().is_empty(), "the dump writes no register");
    e.lines.take().into_iter().map(|l| l.1).collect()
}

/// The one line that says where the front end is.
fn place(lines: &[String]) -> &str {
    let l: Vec<&String> = lines.iter().filter(|l| l.contains("NOTHING PENDING") || l.contains("IDLE LOOP")).collect();
    assert_eq!(l.len(), 1, "{lines:#?}");
    assert!(!l[0].ends_with("..."), "cut: {}", l[0]);
    l[0]
}

const IDLE: &str =
    "ring: NOTHING PENDING -- the front end has consumed every submitted command and is in its idle loop, ";

#[test]
fn the_ring_line_says_idle_only_for_a_front_end_in_the_idle_loop() {
    let (m, mut mem) = (Model::new(), vec![0u64; (OFF_POOL + 0x1000) / 8]);
    let (c, _) = ring_after(3, &mut mem, &m);
    let wait = c.ring_gpu + c.wait_pos * 4;
    for (dma, n) in [(wait, 0), (wait + 8, 2), (wait + 16, 4)] {
        assert_eq!(place(&dump(&c, &m, dma)), format!("{IDLE}{n} words past its WAIT"));
    }
}

/// The hang's own shape (the 2027-01-01 imx8mn loophang records): the front
/// end on the WAIT before the last submit, 24 words short of the idle WAIT,
/// where the old line said NOTHING PENDING.
#[test]
fn the_ring_line_names_a_front_end_stopped_before_the_idle_wait() {
    let (m, mut mem) = (Model::new(), vec![0u64; (OFF_POOL + 0x1000) / 8]);
    let (c, waits) = ring_after(3, &mut mem, &m);
    let at = c.ring_gpu + waits[2] * 4;
    let lines = dump(&c, &m, at);
    assert_eq!(
        place(&lines),
        format!(
            "ring: FRONT END NOT IN ITS IDLE LOOP -- at 0x{at:08x}, 24 words before the idle WAIT; the last submit is not fully consumed"
        )
    );
    assert!(lines.iter().any(|l| l.starts_with(&format!("  ring[{}]", waits[2])) && l.ends_with("<- FE")));
    // one word short is short
    let near = c.ring_gpu + c.wait_pos * 4 - 4;
    assert!(place(&dump(&c, &m, near)).contains(", 1 words before the idle WAIT;"));
}

#[test]
fn the_ring_line_names_a_front_end_behind_the_wrap_or_outside_the_ring() {
    let (m, mut mem) = (Model::new(), vec![0u64; (OFF_POOL + 0x1000) / 8]);
    let mut n = 1;
    let (c, waits) = loop {
        let (c, waits) = ring_after(n, &mut mem, &m);
        if c.wait_pos < waits[waits.len() - 1] {
            break (c, waits);
        }
        n += 1;
    };
    let last = waits[waits.len() - 1];
    let line = dump(&c, &m, c.ring_gpu + last * 4);
    let want = format!(", {} words after the idle WAIT (before the ring's wrap);", last - c.wait_pos);
    assert!(place(&line).contains(&want), "{line:#?}");

    let pool = PHYS as u32 + OFF_POOL as u32 + 0x7a0;
    let words = (pool - c.ring_gpu) / 4 - c.wait_pos;
    for (dma, words) in [(pool, words), (0, (c.ring_gpu + c.wait_pos * 4) / 4)] {
        let line = dump(&c, &m, dma);
        let want = format!("at 0x{dma:08x}, {words} words from the idle WAIT, outside the ring;");
        assert!(place(&line).contains(&want), "{line:#?}");
    }
}
