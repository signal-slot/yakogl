// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of the module clock-gating workaround `hw::init_with` applies
//! on model 0x7000 revisions 0x6202 and 0x6203 as Linux's etnaviv does
//! (`etnaviv_gpu.c`, v6.12 :645-655), and not on 0x6204; of the two
//! default-off gating diagnostics for 0x6203 (`hw::HwOptions::rev6203_gating`,
//! issue #36745) and the one for 0x6204 (`hw::HwOptions::rev6204_gpipe_cg_off`,
//! the same hang on the i.MX8MP); of galcore's whole register init for 0x6203
//! (`hw::HwOptions::rev6203_init_as_galcore`, the same hang again); and of the
//! stall dump's line on where the front end is.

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

/* ---- galcore's register init on 0x6203 (hw::HwOptions::rev6203_init_as_galcore) ---- */

fn galcore_opts(part: (u32, u32), on: bool) -> hw::HwOptions {
    hw::HwOptions { clock_gate_part: Some(part), rev6203_init_as_galcore: on, ..Default::default() }
}

fn id_of(part: (u32, u32)) -> GcIdentity {
    let mut id = GcIdentity { model: part.0, revision: part.1, secure_ahb: true, ..Default::default() };
    id.minor_features[1] = CHIP_MINOR_FEATURES1_MMU_VERSION;
    id
}

/// What a core reset leaves in the registers the init reads, as a worst case:
/// every bit galcore clears set, every bit it sets clear (the model keeps
/// register values over a reset, so the tests put them there).
fn poke_reset_values(m: &Model) {
    m.poke(GC, VIVS_PM_POWER_CONTROLS, 0x0014_0020);
    m.poke(GC, VIVS_PM_MODULE_CONTROLS, 0);
    m.poke(GC, 0x414, 0x0230_0e00);
    m.poke(GC, 0x090, 0x0000_0051);
}

/// The register writes of the reset, the init and the MMU enable, each in
/// order, and the words of the MMU setup stream.
struct Bringup {
    reset: Vec<(u32, u32)>,
    init: Vec<(u32, u32)>,
    mmu: Vec<(u32, u32)>,
    stream: Vec<u32>,
}

/// One bring-up or, over the same `m` and `mem`, one recovery: the shim's
/// order (`gc_render_init_dev` and `reset_reinit`, gc_render.c).
fn bring_up(m: &Model, mem: &mut [u64], id: &GcIdentity, opts: hw::HwOptions) -> Bringup {
    let (e, regs) = (TestEnv::default(), m.base(GC));
    let take = || -> Vec<(u32, u32)> {
        let w = m.writes().iter().map(|w| (w.1, w.2)).collect();
        m.clear_log();
        w
    };
    m.poke(GC, VIVS_MMUv2_SEC_CONTROL, 0);
    m.clear_log();
    hw::reset_with(m, regs, &e, id, opts).unwrap();
    let reset = take();
    poke_reset_values(m);
    m.clear_log();
    hw::init_with(m, regs, &e, opts);
    let init = take();
    let mut c = GcCore::new(regs, mem.as_mut_ptr().cast(), PHYS, mem.len() * 8);
    c.id = id;
    mmu::init(&mut c, &e).unwrap();
    for i in 0..20 {
        c.mem().w32(OFF_MMU_CMD + i * 4, 0);
    }
    mmu::enable_with(&mut c, m, &e, opts).unwrap();
    assert!(c.mmu_on);
    let stream = (0..20).map(|i| c.mem().r32(OFF_MMU_CMD + i * 4)).collect();
    Bringup { reset, init, mmu: take(), stream }
}

/// Every write of the init, in galcore's order: `gckHARDWARE_Construct`'s
/// three, then `gckHARDWARE_InitializeHardware`'s, on the values of
/// [`poke_reset_values`]. 0x008 is not among them.
const GALCORE_INIT: [(u32, u32); 10] = [
    (0x55c, 0x00ff_ffff),
    (0x414, 0x0200_0e00),
    (0x090, 0x0000_0011),
    (0x3a8, 0x0000_0002),
    (0x03c, 0xffff_ffff),
    (0x03c, 0x0000_0000),
    (0x100, 0x0014_0021),
    (0x104, 0x0043_0080),
    (0x10c, 0x015b_0880),
    (0x014, 0xffff_ffff),
];

/// galcore's MMU setup stream, two words a command, and the unused word pair
/// after it.
const GALCORE_STREAM: [(u32, u32); 10] = [
    (0x0801_006b, 0xfffe_0000), // PTA_CONFIG
    (0x0801_0e12, 0x0149_0000), // 0x3848
    (0x0801_0e1e, 0x010a_0000), // 0x3878, selects 0 to 3
    (0x0801_0e1e, 0x010a_0001),
    (0x0801_0e1e, 0x010a_0002),
    (0x0801_0e1e, 0x010a_0003),
    (0x0801_0e02, 0x0000_0701), // semaphore FE -> PE
    (0x4800_0000, 0x0000_0701), // stall
    (0x1000_0000, 0),           // END
    (0, 0),
];

fn pairs(words: &[u32]) -> Vec<(u32, u32)> {
    words.chunks(2).map(|w| (w[0], w[1])).collect()
}

/// The option on, on a first init and on two recoveries over it.
#[test]
fn rev_6203_as_galcore_makes_galcores_writes_on_first_init_and_on_recovery() {
    let m = model_of(NANO);
    let mut mem = vec![0u64; (OFF_POOL + 0x1000) / 8];
    let id = id_of(NANO);
    for round in 0..3 {
        let b = bring_up(&m, &mut mem, &id, galcore_opts(NANO, true));
        // the reset: the pulse eater's third write, and 0x3A8 1 then 0
        let of = |reg: u32| -> Vec<u32> { b.reset.iter().filter(|w| w.0 == reg).map(|w| w.1).collect() };
        assert_eq!(of(0x10c), [0x015b_0880, 0x015b_0881, 0x015b_0880], "round {round}");
        assert_eq!(of(0x3a8), [1, 0], "round {round}");
        assert_eq!(b.init, GALCORE_INIT, "round {round}");
        assert_eq!(pairs(&b.stream), GALCORE_STREAM, "round {round}");
        // the front end is started over all 9 of the stream's 64-bit words
        assert!(b.mmu.contains(&(VIVS_FE_COMMAND_CONTROL, VIVS_FE_COMMAND_CONTROL_ENABLE | 9)), "{:x?}", b.mmu);
    }
}

/// The option off on 0x6203, and on on every other part: the reset, init and
/// MMU writes recorded from the C kernel side, which were the driver's before
/// the option existed.
#[test]
fn without_the_option_or_on_another_part_every_write_is_what_it_was() {
    let writes =
        |t: &[(u8, u32, u32)]| -> Vec<(u32, u32)> { t.iter().filter(|a| a.0 == b'W').map(|a| (a.1, a.2)).collect() };
    for (part, pmc, on) in
        [(NANO, TX, false), (PLUS, 0, false), (PLUS, 0, true), (ST, 0, true), ((0x7000, 0x6202), TX | SE_RA, true)]
    {
        let what = format!("{part:x?} on {on}");
        let m = model_of(part);
        let mut mem = vec![0u64; (OFF_POOL + 0x1000) / 8];
        let id = id_of(part);
        for _ in 0..2 {
            let b = bring_up(&m, &mut mem, &id, galcore_opts(part, on));
            assert_eq!(b.reset, writes(golden::RESET), "{what}");
            let init: Vec<(u32, u32)> = recorded_writes(pmc)
                .into_iter()
                .map(|(o, v)| if o == VIVS_PM_POWER_CONTROLS { (o, v | 0x0014_0020) } else { (o, v) })
                .collect();
            assert_eq!(b.init, init, "{what}");
            // the addresses are this carveout's; the registers and the rest of
            // the values are the record's
            let regs = |w: &[(u32, u32)]| w.iter().map(|w| w.0).collect::<Vec<_>>();
            let want = writes(golden::MMU_ENABLE);
            assert_eq!(regs(&b.mmu), regs(&want), "{what}");
            let control = |w: &[(u32, u32)]| w.iter().find(|w| w.0 == VIVS_FE_COMMAND_CONTROL).unwrap().1;
            assert_eq!(control(&b.mmu), control(&want), "{what}");
            assert_eq!(b.stream[..4], golden::MMU_CMD[..4], "{what}");
            assert!(b.stream[4..].iter().all(|w| *w == 0), "{what}");
        }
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

/// The path from C: one `yd_gc_rev6203_gating`, `yd_gc_rev6204_gpipe_cg_off`
/// or `yd_gc_rev6203_init_as_galcore` (the board's power-on), then
/// `yd_gc_hw_init` again and again (bring-up, recovery, power cycle), on a
/// register block in memory; for galcore's init `yd_gc_reset` and
/// `yd_gc_mmu_enable` too. The only test that calls the setters, whose state is
/// global.
#[cfg(not(target_arch = "aarch64"))]
#[test]
fn one_call_from_the_board_layer_holds_for_every_later_hw_init() {
    use crate::ffi::{yd_gc_hw_init, yd_gc_mmu_enable, yd_gc_reset};
    use crate::ffi::{yd_gc_rev6203_gating, yd_gc_rev6203_init_as_galcore, yd_gc_rev6204_gpipe_cg_off};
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
    // 0x3A8 and 0x10C as a reset leaves them, and the MMU setup stream. The
    // reset gives up (-EBUSY): a block in memory never reads 3D and 2D idle.
    let reset_and_mmu = |part: (u32, u32)| -> ((u32, u32), Vec<(u32, u32)>) {
        let (mut block, mut mem) = (vec![0u32; 0x1000 / 4], vec![0u64; (OFF_POOL + 0x1000) / 8]);
        block[VIVS_HI_IDLE_STATE as usize / 4] = !0;
        let id = id_of(part);
        let mut c = GcCore::new(block.as_mut_ptr() as usize, mem.as_mut_ptr().cast(), PHYS, mem.len() * 8);
        c.id = &id;
        // SAFETY: `regs` is the block above, which outlives the calls; `env` and `id` are valid.
        assert_eq!(unsafe { yd_gc_reset(c.regs, &env, &id) }, -crate::errno::EBUSY);
        // SAFETY: inside the block the calls wrote through its address.
        let at = |o: u32| unsafe { core::ptr::read_volatile((c.regs + o as usize) as *const u32) };
        let after = (at(VIVS_MMUv2_AHB_CONTROL), at(VIVS_PM_PULSE_EATER));
        mmu::init(&mut c, &env).unwrap();
        // SAFETY: as above; `c` has its carveout.
        assert_eq!(unsafe { yd_gc_mmu_enable(&mut c, &env) }, 0);
        (after, pairs(&(0..20).map(|i| c.mem().r32(OFF_MMU_CMD + i * 4)).collect::<Vec<_>>()))
    };
    let usual = reset_and_mmu(NANO);
    assert_eq!(usual.0, (1, 0x015b_0881));
    assert_eq!(usual.1[..3], [(0x0801_006b, 0), (0x1000_0000, 0), (0, 0)]);
    yd_gc_rev6203_init_as_galcore(true);
    assert_eq!(reset_and_mmu(NANO), ((0, 0x015b_0880), GALCORE_STREAM.to_vec()));
    assert_eq!(reset_and_mmu(PLUS), usual);
    // galcore's init: GPIPE gating off on 0x6203, nothing on the others
    for (on, want) in [(true, (0x0014_0021, before.1 | GPIPE)), (false, before)] {
        yd_gc_rev6203_init_as_galcore(on);
        for init in 0..3 {
            assert_eq!(run(NANO), want, "init {init}");
            assert_eq!(run(PLUS), (0x0014_0021, 0x3_0000), "init {init}");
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
