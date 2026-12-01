// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! [`super::verdin_imx95_lvds`] end to end: the display blocks and the LVDS
//! CSR against `model_imx95_display`, TPM5 and GPIO5 against a register file
//! that logs, all on one mock System Manager; every SCMI request and
//! register write in one log: the design note's section 4(b') steps in
//! their order, nothing refused for a domain that is off.

use super::verdin_imx95_lvds::{self as lv, display_down, display_up, Config, Error};
use crate::env::{Env, Level};
use crate::firmware::scmi::{self, Transport};
use crate::ip::tpm_pwm::regs as t;
use crate::mmio::Mmio;
use crate::model_imx95_display::{self as dm, Access, Display, Takes};
use crate::soc::imx95::display;
use crate::soc::imx95::dpu::{self, Framebuffer};
use crate::soc::imx95::sm::{Fault, Status};
use crate::soc::imx95::sm_mock::{Sm, PERM_NONE};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::string::String;
use std::vec::Vec;

pub(crate) const FB: Framebuffer = Framebuffer { addr: 0x9000_0000, stride: 1280 * 4 };

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Ev {
    /// An SCMI request: protocol, message, payload.
    Scmi(u8, u8, Vec<u32>),
    /// A register write: address, value.
    W(usize, u32),
    /// An env wait, µs.
    Wait(u32),
}

pub(crate) type Log = Rc<RefCell<Vec<Ev>>>;

pub(crate) struct LogSm {
    pub(crate) sm: Rc<RefCell<Sm>>,
    log: Log,
}

impl Transport for LogSm {
    fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Result<usize, i32> {
        let n = self.sm.borrow_mut().transfer(tx, rx)?;
        let r = self.sm.borrow().log.last().cloned().unwrap();
        self.log.borrow_mut().push(Ev::Scmi(r.0, r.1, r.2));
        Ok(n)
    }
}

pub(crate) struct LogEnv {
    log: Log,
    pub(crate) lines: RefCell<Vec<String>>,
}

impl Env for LogEnv {
    fn busy_wait_us(&self, us: u32) {
        self.log.borrow_mut().push(Ev::Wait(us));
    }
    fn sleep_ms(&self, ms: u32) {
        self.log.borrow_mut().push(Ev::Wait(ms * 1000));
    }
    fn log_str(&self, _: Level, line: &str) {
        self.lines.borrow_mut().push(line.into());
    }
    // The X12 path has no I2C and no env GPIO: any use is a defect.
    fn i2c_write(&self, bus: u32, _: &[u8]) -> Result<(), i32> {
        panic!("an I2C write on bus {bus}")
    }
    fn i2c_write_read(&self, bus: u32, _: &[u8], _: &mut [u8]) -> Result<(), i32> {
        panic!("an I2C read on bus {bus}")
    }
    fn gpio_set(&self, line: u32, _: bool) -> Result<(), i32> {
        panic!("an env GPIO on line {line}")
    }
}

/// The display model for its blocks (FrameGen0's sequence complete is the
/// model's, in its DISPIRQ0 block: `Display::seq_after`); TPM5 and GPIO5 as
/// a register file (TPM5's PARAM reads a 32-bit counter, as the i.MX 95's).
pub(crate) struct Joined {
    pub(crate) display: Display,
    regs: RefCell<HashMap<usize, u32>>,
    log: Log,
}

fn display_block(a: usize) -> bool {
    (dm::CSR..dm::CSR + 0x1_0000).contains(&a)
        || (dm::LDB..dm::LDB + 0x1_0000).contains(&a)
        || (dm::IL..dm::IL + 0x2_0000).contains(&a)
        || (dm::DPU..dm::DPU + 0x40_0000).contains(&a)
}

impl Mmio for Joined {
    fn read32(&self, a: usize) -> u32 {
        if display_block(a) {
            return self.display.read32(a);
        }
        assert!(
            (lv::TPM5_BASE..lv::TPM5_BASE + 0x1000).contains(&a)
                || (lv::GPIO5_BASE..lv::GPIO5_BASE + 0x1000).contains(&a),
            "a read outside the X12 path's blocks: {a:#x}"
        );
        if a == lv::TPM5_BASE + t::PARAM as usize {
            return 32 << 16 | 4;
        }
        *self.regs.borrow().get(&a).unwrap_or(&0)
    }
    fn write32(&self, a: usize, v: u32) {
        self.log.borrow_mut().push(Ev::W(a, v));
        if display_block(a) {
            self.display.write32(a, v)
        } else {
            assert!(
                (lv::TPM5_BASE..lv::TPM5_BASE + 0x1000).contains(&a)
                    || (lv::GPIO5_BASE..lv::GPIO5_BASE + 0x1000).contains(&a),
                "a write outside the X12 path's blocks: {a:#x}"
            );
            self.regs.borrow_mut().insert(a, v);
        }
    }
    fn read8(&self, _: usize) -> u8 {
        unreachable!()
    }
    fn write8(&self, _: usize, _: u8) {
        unreachable!()
    }
}

pub(crate) struct Rig {
    pub(crate) log: Log,
    pub(crate) m: Joined,
    pub(crate) sm: LogSm,
    pub(crate) env: LogEnv,
}

pub(crate) fn rig() -> Rig {
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let sm = Rc::new(RefCell::new(Sm::verdin()));
    // as the board: FrameGen0's disable latches only with ExtDst0 the
    // display master (vi95-down-latch-study)
    let mut display = Display::new(sm.clone());
    display.faults.master_needed = true;
    Rig {
        m: Joined { display, regs: RefCell::new(HashMap::new()), log: log.clone() },
        sm: LogSm { sm, log: log.clone() },
        env: LogEnv { log: log.clone(), lines: RefCell::new(Vec::new()) },
        log,
    }
}

fn pos(log: &Log, e: &Ev) -> usize {
    log.borrow().iter().position(|x| x == e).unwrap_or_else(|| panic!("{e:?} not in the log"))
}

const FGENABLE: usize = dm::DPU + 0x2b_008c;
const FGSLR: usize = dm::DPU + 0x2b_0090;
const FGSTCTRL: usize = dm::DPU + 0x2b_0008;
/// `DISPIRQ0_INTERRUPTENABLE0`, `_INTERRUPTCLEAR0`, `_INTERRUPTSTATUS0`
/// (`PERI_DISPLAY_SEERIS.h`, NXP's `dpu95-core.c` `dpu_base + 0x381000`),
/// the common-control `IRQ_INTERRUPTSTATUS0` and
/// `DPU95_IRQ_DISENGCFG_SEQCOMPLETE0` (`dpu95.h`), restated.
const DIRQ0_ENABLE0: u32 = 0x38_1008;
const DIRQ0_CLEAR0: u32 = 0x38_1020;
const DIRQ0_STATUS0: u32 = 0x38_102c;
const COMCTRL_STATUS0: u32 = 0x102c;
const SEQ_BIT: u32 = 1 << 20;
/// `DISPIRQ0_LOCKUNLOCK` and `DISPIRQ0_LOCKSTATUS` (`PERI_DISPLAY_SEERIS.h`,
/// offsets 0x381000 and 0x381004), and FrameGen0's `FGENABLE`, restated.
const DIRQ0_LOCKUNLOCK: u32 = 0x38_1000;
const DIRQ0_LOCKSTATUS: u32 = 0x38_1004;
const FGENABLE_OFF: u32 = 0x2b_008c;
const PSOR: usize = lv::GPIO5_BASE + lv::rgpio::PSOR as usize;
const PCOR: usize = lv::GPIO5_BASE + lv::rgpio::PCOR as usize;
const PDDR: usize = lv::GPIO5_BASE + lv::rgpio::PDDR as usize;

#[test]
fn the_board_facts() {
    // TPM5 at 0x42500000, clock 41 + 113; GPIO5 at 0x43850000, pin 4;
    // TPM5 channel 0, 150 Hz, 119 / 255 low-true
    assert_eq!((lv::TPM5_BASE, lv::CLK_TPM5, lv::GPIO5_BASE, lv::EN_PIN), (0x4250_0000, 41 + 113, 0x4385_0000, 4));
    assert_eq!((lv::BACKLIGHT.channel, lv::BACKLIGHT.period_ns, lv::BACKLIGHT.low_true), (0, 6_666_667, true));
    assert_eq!((lv::BACKLIGHT.level, lv::BACKLIGHT.max), (119, 255));
    let c = Config::verdin(FB);
    assert_eq!(c.stream.mode, display::VERDIN_LVDS_10INCH);
    assert!(c.stream.route.pixel_link());
}

#[test]
fn the_steps_in_the_notes_order() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());

    let log = &r.log;
    // step 1: DISPLAY and the LDB PLL; nothing of the CAMERA domain, no
    // DISP1PIX, no I2C
    let pd_on = pos(log, &Ev::Scmi(scmi::PROTO_POWER, scmi::POWER_STATE_SET, vec![0, 13, 0]));
    let pll = pos(log, &Ev::Scmi(scmi::PROTO_CLOCK, scmi::CLOCK_CONFIG_SET, vec![38, 1, 0]));
    assert!(!log
        .borrow()
        .iter()
        .any(|e| matches!(e, Ev::Scmi(_, _, w) if w.contains(&3) && w.len() == 3 && w[1] == 3)));
    assert!(!log.borrow().iter().any(|e| matches!(e, Ev::Scmi(p, m, w)
        if *p == scmi::PROTO_CLOCK && *m == scmi::CLOCK_CONFIG_SET && w[0] == 80)));
    // step 2: the engine clock = LDB PLL / 7; step 4: the interleaver; 5:
    // the DPU; the pixel link
    let sel = pos(log, &Ev::W(dm::CSR, 2));
    let il = pos(log, &Ev::W(dm::IL, 0x600));
    let pl = pos(log, &Ev::W(dm::CSR + 0x8, 0x3));
    // step 3: the LDB, its 100 ms restart
    let gates = pos(log, &Ev::W(dm::LDB, 0x14));
    let parked = pos(log, &Ev::W(dm::LDB + 0x8, 0x7));
    let wait = pos(log, &Ev::Wait(100_000));
    let phy = pos(log, &Ev::W(dm::LDB + 0x8, 0x1075));
    // step 5: FrameGen0 on
    let fg = pos(log, &Ev::W(FGENABLE, 1));
    // step 6: TPM5's clock, the PWM (channel 0 low-true, the counter
    // started), then the enable
    let tpm_clk = pos(log, &Ev::Scmi(scmi::PROTO_CLOCK, scmi::CLOCK_CONFIG_SET, vec![154, 1, 0]));
    let cnsc = pos(log, &Ev::W(lv::TPM5_BASE + t::cnsc(0) as usize, 0x24));
    let run = pos(log, &Ev::W(lv::TPM5_BASE + t::SC as usize, 0x08));
    let en = pos(log, &Ev::W(PSOR, 1 << 4));
    let dir = pos(log, &Ev::W(PDDR, 1 << 4));
    assert!(pd_on < pll && pll < sel && sel < il && il < pl);
    assert!(pl < gates && gates < parked && parked < wait && wait < phy && phy < fg);
    assert!(fg < tpm_clk && tpm_clk < cnsc && cnsc < run && run < en && en < dir);

    // what came up
    assert_eq!((up.stream.prepared.pix_hz, up.tpm_hz), (71_100_000, 24_000_000));
    assert_eq!(up.ldb, [0x14, 0x0008_2221, 0x1075, 0]);
    assert_eq!((up.backlight.modulo, up.backlight.cnv), (159_999, 74_666));
    assert_eq!(r.m.display.scanned(), Some(FB.addr));
    assert_eq!(
        r.env.lines.borrow().last().map(String::as_str),
        Some(
            "verdin-imx95 LVDS: 1280x800 at 71100 kHz (LDB PLL / 7), LDB 0x00000014 0x00082221 0x00001075 0x00000000, backlight 119/255 low-true"
        )
    );
    let _ = sm;
}

#[test]
fn down_turns_the_backlight_off_first_then_stops_frame_gen_then_the_ldb_then_the_power() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.log.borrow_mut().clear();
    r.m.display.clear_log();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    let log = &r.log;
    let en_off = pos(log, &Ev::W(PCOR, 1 << 4));
    let tpm_off = pos(log, &Ev::Scmi(scmi::PROTO_CLOCK, scmi::CLOCK_CONFIG_SET, vec![154, 0, 0]));
    let phy_off = pos(log, &Ev::W(dm::LDB + 0x8, 0));
    let gate = pos(log, &Ev::W(dm::LDB, 0x1E));
    let pl_off = pos(log, &Ev::W(dm::CSR + 0x8, 0x2));
    let fg_off = pos(log, &Ev::W(FGENABLE, 0));
    let pll_off = pos(log, &Ev::Scmi(scmi::PROTO_CLOCK, scmi::CLOCK_CONFIG_SET, vec![37, 0, 0]));
    let pd_off = pos(log, &Ev::Scmi(scmi::PROTO_POWER, scmi::POWER_STATE_SET, vec![0, 13, 0x4000_0000]));
    // FrameGen0 stops before any LDB register is touched
    assert!(en_off < tpm_off && tpm_off < fg_off && fg_off < phy_off);
    assert!(phy_off < gate && gate < pl_off);
    assert!(pl_off < pll_off && pll_off < pd_off);
    // the FGSLR shadow token right after FGENABLE 0 (beyond Linux's
    // dpu95_crtc_disable, lv::fg_stop), no FGSTCTRL write: the token path
    // stopped it
    assert_eq!(pos(log, &Ev::W(FGSLR, 1)), fg_off + 1);
    assert!(!log.borrow().iter().any(|e| matches!(*e, Ev::W(a, _) if a == FGSTCTRL)));
    // in the display blocks' own log (reads too): FGENABLE 0, the
    // sequence complete in DISPIRQ0, the FGENSTS read, then the LDB gate
    let dlog = r.m.display.log();
    let at = |a: Access| dlog.iter().position(|x| *x == a).unwrap_or_else(|| panic!("{a:?} not in the log"));
    let fg_off = at(Access::W("dpu", 0x2b_008c, 0));
    let seq = dlog.iter().position(|x| matches!(x, Access::R("dpu", DIRQ0_STATUS0, v) if v & SEQ_BIT != 0)).unwrap();
    // the first FGENSTS poll after the sequence complete (the readback
    // right after FGENABLE 0 reads it once before)
    let ensts = seq + dlog[seq..].iter().position(|x| matches!(x, Access::R("dpu", 0x2b_0094, _))).unwrap();
    let gate = at(Access::W("ldb", 0x0, 0x1E));
    assert!(fg_off < seq && seq < ensts && ensts < gate, "{dlog:?}");
    // the frame counter is read six times before the LDB gate: after
    // FGENABLE 0 and before the first sequence-complete poll, when that wait
    // ends, before the first FGENSTS poll, when that wait ends, and twice
    // for the stopped-counter line
    let first_poll =
        dlog.iter().position(|x| matches!(x, Access::R("dpu", DIRQ0_STATUS0, _))).expect("a DISPIRQ0 poll");
    let ts: Vec<usize> =
        dlog.iter().enumerate().filter(|(_, x)| matches!(x, Access::R("dpu", 0x2b_0098, _))).map(|(i, _)| i).collect();
    let before_gate: Vec<usize> = ts.into_iter().filter(|&i| i < gate).collect();
    assert_eq!(before_gate.len(), 6, "{dlog:?}");
    assert!(fg_off < before_gate[0] && before_gate[0] < first_poll, "{dlog:?}");
    assert!(seq < before_gate[1] && before_gate[1] < before_gate[2] && before_gate[2] < ensts, "{dlog:?}");
    assert!(before_gate[3] > ensts && before_gate[3] < before_gate[4], "{dlog:?}");
    assert!(!sm.sm.borrow().on(13) && !sm.sm.borrow().enabled(38) && !sm.sm.borrow().enabled(154));
    assert!(r.m.display.refused().is_empty());
}

#[test]
fn a_denied_backlight_clock_leaves_the_picture_up_and_dark() {
    let r = rig();
    let mut sm = r.sm;
    sm.sm.borrow_mut().clk_perm.insert(lv::CLK_TPM5, PERM_NONE);
    let e = display_up(&mut sm, &r.m, &r.env, &Config::verdin(FB)).unwrap_err();
    assert_eq!(e, Error::BacklightClock { msg: scmi::CLOCK_CONFIG_SET, fault: Fault::Refused(Status::Denied) });
    // FrameGen0 runs; neither the PWM nor the enable was touched
    assert!(r.log.borrow().contains(&Ev::W(FGENABLE, 1)));
    assert!(!r
        .log
        .borrow()
        .iter()
        .any(|e| matches!(*e, Ev::W(a, _) if (lv::TPM5_BASE..lv::TPM5_BASE + 0x1000).contains(&a))));
    assert!(!r
        .log
        .borrow()
        .iter()
        .any(|e| matches!(*e, Ev::W(a, _) if (lv::GPIO5_BASE..lv::GPIO5_BASE + 0x1000).contains(&a))));
}

#[test]
fn a_denied_ldb_pll_touches_no_register() {
    let r = rig();
    let mut sm = r.sm;
    sm.sm.borrow_mut().clk_perm.insert(38, PERM_NONE);
    let e = display_up(&mut sm, &r.m, &r.env, &Config::verdin(FB)).unwrap_err();
    assert!(matches!(e, Error::Display(display::Error::Power(_))), "{e:?}");
    assert!(!r.log.borrow().iter().any(|e| matches!(e, Ev::W(..))));
}

#[test]
fn a_dpu_that_never_syncs_leaves_the_backlight_dark() {
    let mut r = rig();
    r.m.display.faults.no_sync = true;
    let mut sm = r.sm;
    let e = display_up(&mut sm, &r.m, &r.env, &Config::verdin(FB)).unwrap_err();
    assert!(matches!(e, Error::Display(display::Error::NoSync(_))), "{e:?}");
    // the LDB was up; no TPM5 clock request, no PWM, no enable
    assert!(r.log.borrow().contains(&Ev::W(dm::LDB + 0x8, 0x1075)));
    assert!(!r.log.borrow().iter().any(|e| matches!(e, Ev::Scmi(_, _, w) if w.first() == Some(&154))));
    assert!(!r.log.borrow().iter().any(|e| matches!(*e, Ev::W(a, _) if a == PSOR)));
}

/// FrameGen0's enable status clears only when the running frame ends, and a
/// frame ends only while the LDB's clocks run (board record
/// 20261127-1806-triangle-472630df: `NotStopped(fgensts: 1)`). Gating the
/// LDB first leaves the status at 1 for ever.
#[test]
fn down_waits_for_the_last_frame_before_it_gates_the_ldb() {
    let mut r = rig();
    r.m.display.faults.frame_end_needed = true;
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.log.borrow_mut().clear();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    assert!(!sm.sm.borrow().on(13));
    assert!(r.m.display.refused().is_empty());
}

/// When the stop fails the LDB is still down, the first error comes back and
/// the display's power stays on.
#[test]
fn a_frame_gen_that_never_stops_still_brings_the_ldb_down_and_returns_not_stopped() {
    let mut r = rig();
    r.m.display.faults.fg_stuck = true;
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.log.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::Display(display::Error::NotStopped(fg)) = e else { panic!("{e:?}") };
    // the token path's 1 s, then the fallback's whole wait: the error
    // carries the fallback's frame counter
    let w = fg.stop.expect("the frame counter is in the error");
    assert_eq!(w.waited_us, lv::FORCE_STOP_BUDGET_US);
    assert!(r.log.borrow().contains(&Ev::W(FGSTCTRL, 0x4000_0001)));
    assert!(w.frame_end() > w.frame_start(), "{w:?}");
    assert!(r.log.borrow().contains(&Ev::W(dm::LDB, 0x1E)));
    assert!(sm.sm.borrow().on(13));
}

/// The down waits for FrameGen0's sequence complete (DISPIRQ0
/// `INTERRUPTSTATUS0` bit 20, where Linux takes it) before it touches the
/// LDB, in Linux's `dpu95_crtc_disable` order: a stale bit cleared and the
/// event enabled in DISPIRQ0, `FGENABLE` = 0 and then (beyond Linux) the
/// `FGSLR` token, the bit polled until it sets (here on the fifth read),
/// cleared, the event masked again, and only then the LDB's clocks gated.
#[test]
fn down_gates_the_ldb_only_after_frame_gen_reports_its_sequence_complete() {
    let mut r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = Some(5);
    r.log.borrow_mut().clear();
    r.m.display.clear_log();
    r.env.lines.borrow_mut().clear();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    assert_eq!(lv::SEQ_COMPLETE0, SEQ_BIT);
    assert_eq!(lv::SEQ_COMPLETE_BUDGET_US, 1_000_000);
    assert_eq!(lv::DISP_IRQ0 + lv::disp_irq::INTERRUPTSTATUS0, DIRQ0_STATUS0);

    let dlog = r.m.display.log();
    let at = |a: Access| dlog.iter().position(|x| *x == a).unwrap_or_else(|| panic!("{a:?} not in the log"));
    let cleared = at(Access::W("dpu", DIRQ0_CLEAR0, SEQ_BIT));
    let enabled = at(Access::W("dpu", DIRQ0_ENABLE0, SEQ_BIT));
    let fg_off = at(Access::W("dpu", 0x2b_008c, 0));
    let masked = at(Access::W("dpu", DIRQ0_ENABLE0, 0));
    let gate = at(Access::W("ldb", 0x0, 0x1E));
    let polls: Vec<usize> = dlog
        .iter()
        .enumerate()
        .filter(|(i, a)| *i > fg_off && *i < masked && matches!(a, Access::R("dpu", DIRQ0_STATUS0, _)))
        .map(|(i, _)| i)
        .collect();
    assert!(cleared < enabled && enabled < fg_off, "{dlog:?}");
    // the shadow token right after the stop, once
    assert_eq!(dlog[fg_off + 1], Access::W("dpu", 0x2b_0090, 1), "{dlog:?}");
    assert_eq!(dlog.iter().filter(|a| matches!(a, Access::W("dpu", 0x2b_0090, _))).count(), 1);
    // the common-control word is not what is waited on
    assert!(!dlog[fg_off..gate].iter().any(|a| matches!(a, Access::R("dpu", COMCTRL_STATUS0, _))), "{dlog:?}");
    // five polls, the fifth saw the bit, all before the gate; no LDB
    // register touched before the fifth
    assert_eq!(polls.len(), 5, "{dlog:?}");
    assert!(matches!(dlog[polls[4]], Access::R(_, _, v) if v & SEQ_BIT != 0), "{dlog:?}");
    assert!(polls[4] < gate, "{dlog:?}");
    assert!(!dlog[..polls[4]].iter().any(|a| matches!(a, Access::W("ldb", ..))), "{dlog:?}");
    // the bit cleared after it was seen, the event masked, then the gate
    let reclear = dlog.iter().rposition(|a| *a == Access::W("dpu", DIRQ0_CLEAR0, SEQ_BIT)).unwrap();
    assert!(polls[4] < reclear && reclear < masked && masked < gate, "{dlog:?}");
    assert_eq!(r.m.display.peek("dpu", DIRQ0_STATUS0) & SEQ_BIT, 0);
    // four poll steps waited between the five reads
    let waits: Vec<u32> = r
        .log
        .borrow()
        .iter()
        .filter_map(|e| match e {
            Ev::Wait(us) => Some(*us),
            _ => None,
        })
        .collect();
    assert_eq!(&waits[..4], &[dpu::POLL_STEP_US; 4]);
    let lines = r.env.lines.borrow();
    // the model's FrameGen0 reads stopped at once once FGENABLE is 0 (the
    // board may read FGENSTS 0x1 there: its running frame ends first)
    assert_eq!(
        lines[..13],
        [
            "verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked",
            "verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)",
            "verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x0: unlocked",
            "verdin-imx95 X12: EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 before the stop",
            "verdin-imx95 X12: before the stop FGENSTS 0x1 FGSTCTRL 0x00000001",
            "verdin-imx95 LVDS down: FGENABLE 0, then the FGSLR token",
            "verdin-imx95 X12: FGSLR token written",
            "verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x0 FGSTCTRL 0x00000001",
            "verdin-imx95 LVDS down: waiting up to 1000000 us for SeqComplete0",
            "verdin-imx95 LVDS down: polling DISPIRQ0 at DPU+0x38102c bit 20",
            "verdin-imx95 LVDS down: SeqComplete0 after 400 us (5 polls)",
            "verdin-imx95 X12: after the token FGENSTS 0x0 FGSTCTRL 0x00000001",
            "verdin-imx95 X12: FrameGen0 stopped by token",
        ]
    );
    assert!(lines[13].starts_with("verdin-imx95 LVDS down: frame "), "{lines:?}");
    assert!(lines[13].ends_with(", FGENSTS stopped"), "{lines:?}");
    drop(lines);
    assert!(!sm.sm.borrow().on(13) && !sm.sm.borrow().enabled(38));
    assert!(r.m.display.refused().is_empty());
}

/// FrameGen0's sequence never completes and nothing stops it (as the board
/// at f3c96af4): the down gives up after its 1 s and the Force_Disable
/// fallback's wait, returns the timeout with what the DPU read, and leaves
/// the LDB's clocks ungated and the display's power on.
#[test]
fn a_sequence_that_never_completes_times_out_and_leaves_the_ldb_clocks_on() {
    let mut r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = None;
    r.m.display.faults.disable_takes = Takes::Never;
    r.log.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::SeqTimeout { wait, comctrl, fg } = e else { panic!("{e:?}") };
    assert_eq!(wait.waited_us, lv::SEQ_COMPLETE_BUDGET_US);
    assert_eq!(wait.polls, lv::SEQ_COMPLETE_BUDGET_US / dpu::POLL_STEP_US + 1);
    assert_eq!((wait.irq & SEQ_BIT, comctrl & SEQ_BIT), (0, 0));
    // FrameGen0 ran on: the counter moved over the 1 s
    assert!(!wait.frozen(), "{wait:?}");
    // the event is masked again on the way out
    assert_eq!(r.m.display.peek("dpu", DIRQ0_ENABLE0), 0);
    assert_eq!((fg.fgenable, fg.fgensts), (0, 1));
    let log = r.log.borrow();
    let waited: u32 = log
        .iter()
        .filter_map(|e| match e {
            Ev::Wait(us) => Some(*us),
            _ => None,
        })
        .sum();
    // the 1 s, the fallback's wait, then the frame counter's watch
    assert_eq!(waited, lv::SEQ_COMPLETE_BUDGET_US + lv::FORCE_STOP_BUDGET_US + lv::FRAME_CHECK_US);
    // the token, then Force_Disable, both before the timeout
    assert!(log.contains(&Ev::W(FGSLR, 1)) && log.contains(&Ev::W(FGSTCTRL, 0x4000_0001)));
    // FrameGen0 was told to stop; no LDB register was written after it
    let fg_off = log.iter().position(|e| *e == Ev::W(FGENABLE, 0)).unwrap();
    assert!(!log[fg_off..].iter().any(|e| matches!(*e, Ev::W(a, _) if (dm::LDB..dm::LDB + 0x1_0000).contains(&a))));
    drop(log);
    // the LDB still reads as the up left it (`ldb::up`: 0x14, not gated)
    assert_eq!(r.m.display.peek("ldb", 0x0), 0x14);
    assert!(sm.sm.borrow().on(13) && sm.sm.borrow().enabled(38));
    assert!(r.env.lines.borrow().iter().any(|l| l.contains("no SeqComplete0 in 1000000 us: COMCTRL 0x")));
    assert!(r.env.lines.borrow().contains(&"verdin-imx95 X12: FrameGen0 not stopped".to_string()));
}

/// The lines of one failed wait, from the first `X12: <what> after` on.
fn failure_lines(env: &LogEnv, what: &str) -> Vec<String> {
    let lines = env.lines.borrow();
    let head = format!("verdin-imx95 X12: {what} after ");
    let i = lines.iter().position(|l| l.starts_with(&head)).unwrap_or_else(|| panic!("no {head:?} in {lines:?}"));
    lines[i..(i + 10).min(lines.len())].to_vec()
}

/// A timeout prints the wait, one value group per line: the time, the
/// FrameGen0 state, the raw DISPIRQ0 status, the frame counter, its
/// verdict, FGTIMESTAMP at the start and at the end, then the three
/// status words (+0x201C, +0x2020, +0x2B0008), one line each.
/// Here nothing stops FrameGen0 (as the board): the counter moves.
#[test]
fn a_sequence_timeout_logs_the_frame_counter_the_timestamps_and_the_irq_status() {
    let mut r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = None;
    r.m.display.faults.disable_takes = Takes::Never;
    // words the three extra reads must show (read at the end of the
    // sequence wait, before the fallback's Force_Disable)
    r.m.write32(dm::DPU + 0x201c, 0x1111_0001);
    r.m.write32(dm::DPU + 0x2020, 0x2222_8002);
    r.m.write32(dm::DPU + 0x2b_0008, 0x3333_0003);
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::SeqTimeout { wait, .. } = e else { panic!("{e:?}") };
    assert_eq!(
        (wait.reads.display_static, wait.reads.extdst0_static, wait.reads.fgstctrl),
        (0x1111_0001, 0x2222_8002, 0x3333_0003)
    );
    let (f, ts, g, te) = (wait.frame_start(), wait.ts_start, wait.frame_end(), wait.ts_end);
    assert!(g > f, "{wait:?}");
    let l = failure_lines(&r.env, "no SeqComplete0");
    assert_eq!(
        l,
        vec![
            "verdin-imx95 X12: no SeqComplete0 after 1000000 us (10001 polls)".to_string(),
            "verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1".to_string(),
            format!("verdin-imx95 X12: DISPIRQ0 INTERRUPTSTATUS0 {:#010x}", wait.irq),
            format!("verdin-imx95 X12: frame counter {f} -> {g} ({} frames)", g - f),
            "verdin-imx95 X12: moving: FrameGen0 still runs frames".to_string(),
            format!("verdin-imx95 X12: FGTIMESTAMP start 0x{ts:08x} (frame {f} line 0)"),
            format!("verdin-imx95 X12: FGTIMESTAMP end 0x{te:08x} (frame {g} line 0)"),
            "verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x11110001".to_string(),
            "verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC 0x22228002".to_string(),
            "verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x33330003".to_string(),
        ]
    );
}

/// A FrameGen0 that keeps running after the disable and never completes
/// its sequence: the counter moved over the 1 s, and the line says so.
#[test]
fn a_sequence_timeout_with_a_running_frame_gen_says_moving() {
    let mut r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = None;
    r.m.display.faults.fg_stuck = true;
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::SeqTimeout { wait, fg, .. } = e else { panic!("{e:?}") };
    assert!(!wait.frozen() && wait.frames() > 0, "{wait:?}");
    assert_eq!(fg.fgensts, 1);
    let l = failure_lines(&r.env, "no SeqComplete0");
    assert_eq!(l[1], "verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1", "{l:?}");
    assert_eq!(l[4], "verdin-imx95 X12: moving: FrameGen0 still runs frames", "{l:?}");
    assert!(l[5].starts_with(&format!("verdin-imx95 X12: FGTIMESTAMP start 0x{:08x} ", wait.ts_start)), "{l:?}");
    assert!(l[6].starts_with(&format!("verdin-imx95 X12: FGTIMESTAMP end 0x{:08x} ", wait.ts_end)), "{l:?}");
    assert!(l[7].starts_with("verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x"), "{l:?}");
    assert!(l[8].starts_with("verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC 0x"), "{l:?}");
    assert!(l[9].starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x"), "{l:?}");
}

/// The NotStopped path (the sequence completed, FGENSTS stayed 1 through the
/// token path and the fallback) prints the same report for the fallback's
/// FGENSTS wait.
#[test]
fn a_frame_gen_still_running_logs_the_same_report() {
    let mut r = rig();
    r.m.display.faults.fg_stuck = true;
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::Display(display::Error::NotStopped(fg)) = e else { panic!("{e:?}") };
    let w = fg.stop.unwrap();
    let l = failure_lines(&r.env, "FrameGen0 still running");
    assert_eq!(l[0], "verdin-imx95 X12: FrameGen0 still running after 100000 us (1001 polls)", "{l:?}");
    assert_eq!(l[1], "verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1", "{l:?}");
    assert_eq!(
        l[3],
        format!("verdin-imx95 X12: frame counter {} -> {} ({} frames)", w.frame_start(), w.frame_end(), w.frames())
    );
    assert_eq!(l[4], "verdin-imx95 X12: moving: FrameGen0 still runs frames", "{l:?}");
    assert!(l[5].starts_with("verdin-imx95 X12: FGTIMESTAMP start 0x"), "{l:?}");
    assert!(l[6].starts_with("verdin-imx95 X12: FGTIMESTAMP end 0x"), "{l:?}");
    assert!(l[7].starts_with("verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x"), "{l:?}");
    assert!(l[9].starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x"), "{l:?}");
}

/// No line of either failure is cut at the console's line length.
#[test]
fn no_failure_line_is_cut() {
    for (seq_after, stuck, takes) in
        [(None, false, Takes::Never), (None, true, Takes::Write), (Some(1), true, Takes::Write)]
    {
        let mut r = rig();
        let mut sm = r.sm;
        let cfg = Config::verdin(FB);
        r.m.display.faults.fg_stuck = stuck;
        r.m.display.faults.disable_takes = takes;
        let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
        r.m.display.seq_after = seq_after;
        display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
        for l in r.env.lines.borrow().iter() {
            assert!(l.len() <= crate::env::LINE_MAX && !l.ends_with("..."), "{} bytes: {l}", l.len());
        }
    }
}

/// One down after an up, its result and the lines it printed: the
/// sequence completing or not, FrameGen0 stuck or not, DISPIRQ0 locked
/// before the down or as the reset leaves it. A sequence that never
/// completes comes with a disable nothing takes (as the board), so the
/// down times out.
fn down_lines(seq_after: Option<u32>, stuck: bool, locked: bool) -> (Result<(), Error>, Vec<String>, Rig) {
    let mut r = rig();
    let cfg = Config::verdin(FB);
    r.m.display.faults.fg_stuck = stuck;
    if seq_after.is_none() {
        r.m.display.faults.disable_takes = Takes::Never;
    }
    let up = display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = seq_after;
    if locked {
        r.m.display.lock_disp_irq0();
    }
    r.env.lines.borrow_mut().clear();
    r.m.display.clear_log();
    let res = display_down(&mut r.sm, &r.m, &r.env, &cfg, &up.stream);
    let lines = r.env.lines.borrow().clone();
    (res, lines, r)
}

/// Every line the down prints, on each of its paths (done, the sequence
/// timeout with a frozen and with a moving counter, FrameGen0 still
/// running; DISPIRQ0 unlocked and locked), is under 100 characters: the
/// board's console cut the longer ones.
#[test]
fn every_line_of_the_down_is_under_100_characters() {
    assert_eq!(lv::DIAG_LINE_MAX, 100);
    let mut seen = 0;
    for locked in [false, true] {
        for (seq_after, stuck) in [(Some(1), false), (None, false), (None, true), (Some(1), true)] {
            let (_, lines, _) = down_lines(seq_after, stuck, locked);
            assert!(lines.len() >= 8, "{lines:?}");
            for l in &lines {
                assert!(l.len() < lv::DIAG_LINE_MAX, "{} characters: {l}", l.len());
                seen += 1;
            }
        }
    }
    assert!(seen > 100);
}

/// The widest values still fit: a full frame counter and line index, the
/// longest `what`, all-ones words.
#[test]
fn the_failure_report_fits_with_the_widest_values() {
    let r = rig();
    let fg = dpu::FgStatus { fgenable: u32::MAX, fgensts: u32::MAX, fgchstat: u32::MAX, stop: None };
    let mut lines = Vec::new();
    for (ts_start, ts_end) in [(u32::MAX, u32::MAX), (0, u32::MAX)] {
        let mut w = timed_out();
        (w.irq, w.waited_us, w.polls, w.ts_start, w.ts_end) = (u32::MAX, u32::MAX, u32::MAX, ts_start, ts_end);
        w.reads = dpu::StopReads { display_static: u32::MAX, extdst0_static: u32::MAX, fgstctrl: u32::MAX };
        lv::log_stop_wait(&r.env, "FrameGen0 still running", &fg, &w);
    }
    for lockstatus in [0, 0x111, u32::MAX] {
        for enable in [0, u32::MAX] {
            lv::log_disp_irq0_lock(&r.env, &lv::IrqLock { lockstatus, enable }, true);
        }
    }
    lines.extend(r.env.lines.borrow().iter().cloned());
    assert!(lines.len() >= 20 + 6 * 2);
    for l in &lines {
        assert!(l.len() < lv::DIAG_LINE_MAX, "{} characters: {l}", l.len());
    }
}

/// The `StopWait` of a down that timed out, for a test to overwrite.
fn timed_out() -> dpu::StopWait {
    match down_lines(None, false, false).0 {
        Err(Error::SeqTimeout { wait, .. }) => wait,
        e => panic!("{e:?}"),
    }
}

/// DISPIRQ0 unlocked (the reset state): LOCKSTATUS is read before the
/// block is written, never LOCKUNLOCK; the enable reads back; the down
/// says "unlocked" and completes, with no line about a lock.
#[test]
fn an_unlocked_dispirq0_is_read_reported_and_the_down_completes() {
    let (res, lines, r) = down_lines(Some(1), false, false);
    res.unwrap();
    let dlog = r.m.display.log();
    let at = |a: Access| dlog.iter().position(|x| *x == a).unwrap_or_else(|| panic!("no {a:?} in {dlog:?}"));
    let status = at(Access::R("dpu", DIRQ0_LOCKSTATUS, 0));
    let clear = at(Access::W("dpu", DIRQ0_CLEAR0, SEQ_BIT));
    let enable = at(Access::W("dpu", DIRQ0_ENABLE0, SEQ_BIT));
    let back = at(Access::R("dpu", DIRQ0_ENABLE0, SEQ_BIT));
    let fg_off = at(Access::W("dpu", FGENABLE_OFF, 0));
    assert!(status < clear && clear < enable && enable < back && back < fg_off, "{dlog:?}");
    // as Linux: no key is written, the write-only word is not read
    assert!(!dlog.iter().any(|a| matches!(a, Access::W("dpu", DIRQ0_LOCKUNLOCK, _))));
    assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());
    assert!(lines.contains(&"verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked".to_string()), "{lines:?}");
    assert!(
        lines.contains(&"verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)".to_string()),
        "{lines:?}"
    );
    assert!(!lines.iter().any(|l| l.contains("locked:") || l.contains("is locked")), "{lines:?}");
}

/// DISPIRQ0 locked: the down reads it, says so and why its wait cannot be
/// trusted (the clear and the enable are not taken; Linux never unlocks),
/// writes no key, and still waits. The model's status latches while
/// locked, so here the sequence is seen and the down completes.
#[test]
fn a_locked_dispirq0_is_reported_and_left_locked() {
    let (res, lines, r) = down_lines(Some(1), false, true);
    res.unwrap();
    let dlog = r.m.display.log();
    assert!(dlog.contains(&Access::R("dpu", DIRQ0_LOCKSTATUS, 1)), "{dlog:?}");
    assert!(dlog.contains(&Access::R("dpu", DIRQ0_ENABLE0, 0)), "{dlog:?}");
    assert!(!dlog.iter().any(|a| matches!(a, Access::W("dpu", DIRQ0_LOCKUNLOCK, _))));
    // the block refused what the down wrote to it: the stale clear, the
    // enable, the clear after the wait, the mask
    assert_eq!(
        r.m.display.refused(),
        vec![
            Access::W("dpu", DIRQ0_CLEAR0, SEQ_BIT),
            Access::W("dpu", DIRQ0_ENABLE0, SEQ_BIT),
            Access::W("dpu", DIRQ0_CLEAR0, SEQ_BIT),
            Access::W("dpu", DIRQ0_ENABLE0, 0),
        ]
    );
    let i = lines.iter().position(|l| l == "verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x1: locked").expect("the lock line");
    assert_eq!(
        lines[i + 1..i + 5],
        [
            "verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00000000 (wrote 0x00100000)",
            "verdin-imx95 X12: DISPIRQ0 is locked: Linux never unlocks it, nor do we",
            "verdin-imx95 X12: locked: INTERRUPTCLEAR0/ENABLE0 writes are not taken",
            "verdin-imx95 X12: locked: a SeqComplete0 seen may be stale, or never show",
        ]
    );
    // the lock is reported before FrameGen0 is told to stop
    let stop = lines.iter().position(|l| l.contains("FGENABLE 0, then the FGSLR token")).unwrap();
    assert!(i < stop, "{lines:?}");
}

/// Locked and no sequence complete: the timeout's report ends with the
/// lock and the enable word again, as errors, after the wait's lines
/// (the last of them is the FGSTCTRL word), then the frame counter line.
#[test]
fn a_timeout_with_a_locked_dispirq0_repeats_the_lock_in_its_report() {
    let (res, lines, _) = down_lines(None, false, true);
    assert!(matches!(res, Err(Error::SeqTimeout { .. })), "{res:?}");
    let end = lines.iter().position(|l| l.starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x")).unwrap();
    assert_eq!(
        lines[end + 1..lines.len() - 1],
        [
            "verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x1: locked",
            "verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00000000 (wrote 0x00100000)",
            "verdin-imx95 X12: DISPIRQ0 is locked: Linux never unlocks it, nor do we",
            "verdin-imx95 X12: locked: INTERRUPTCLEAR0/ENABLE0 writes are not taken",
            "verdin-imx95 X12: locked: a SeqComplete0 seen may be stale, or never show",
        ]
    );
    // the unlocked timeout ends with the two value lines only; the enable
    // word is the one read back before the wait, when the bit was set
    let (_, lines, _) = down_lines(None, false, false);
    let end = lines.iter().position(|l| l.starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x")).unwrap();
    assert_eq!(
        lines[end + 1..lines.len() - 1],
        [
            "verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked",
            "verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)",
        ]
    );
    // nothing took the model's disable: the counter still moves
    assert!(lines.last().unwrap().starts_with("verdin-imx95 X12: frame counter NOT stopped: frame "), "{lines:?}");
}

/// The model's lock, by its keys (`PERI_DISPLAY_SEERIS.h`): the lock key
/// from reset locks, the unlock key unlocks, the freeze key ends both; a
/// locked block drops a write to its words and still reads.
#[test]
fn the_models_dispirq0_lock_follows_the_keys() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    let a = |off: u32| dm::DPU + off as usize;
    use lv::disp_irq_lock as k;
    assert_eq!((k::LOCKUNLOCK + lv::DISP_IRQ0, k::LOCKSTATUS + lv::DISP_IRQ0), (DIRQ0_LOCKUNLOCK, DIRQ0_LOCKSTATUS));
    assert_eq!(r.m.read32(a(DIRQ0_LOCKSTATUS)), 0);
    r.m.write32(a(DIRQ0_LOCKUNLOCK), 0x1234_5678);
    assert_eq!(r.m.read32(a(DIRQ0_LOCKSTATUS)), 0);
    r.m.write32(a(DIRQ0_LOCKUNLOCK), k::KEY_LOCK);
    assert_eq!(r.m.read32(a(DIRQ0_LOCKSTATUS)), k::LOCKED);
    r.m.write32(a(DIRQ0_ENABLE0), SEQ_BIT);
    assert_eq!(r.m.read32(a(DIRQ0_ENABLE0)), 0);
    r.m.write32(a(DIRQ0_LOCKUNLOCK), k::KEY_UNLOCK);
    assert_eq!(r.m.read32(a(DIRQ0_LOCKSTATUS)), 0);
    r.m.write32(a(DIRQ0_ENABLE0), SEQ_BIT);
    assert_eq!(r.m.read32(a(DIRQ0_ENABLE0)), SEQ_BIT);
    // two unlocks deep: one lock key does not lock
    r.m.write32(a(DIRQ0_LOCKUNLOCK), k::KEY_UNLOCK);
    r.m.write32(a(DIRQ0_LOCKUNLOCK), k::KEY_LOCK);
    assert_eq!(r.m.read32(a(DIRQ0_LOCKSTATUS)), 0);
    r.m.write32(a(DIRQ0_LOCKUNLOCK), k::KEY_LOCK);
    r.m.write32(a(DIRQ0_LOCKUNLOCK), k::KEY_FREEZE);
    assert_eq!(r.m.read32(a(DIRQ0_LOCKSTATUS)), k::LOCKED | k::FROZEN);
    r.m.write32(a(DIRQ0_LOCKUNLOCK), k::KEY_UNLOCK);
    assert_eq!(r.m.read32(a(DIRQ0_LOCKSTATUS)), k::LOCKED | k::FROZEN);
    // the key word is write-only
    assert_eq!(r.m.read32(a(DIRQ0_LOCKUNLOCK)), 0);
    assert!(r.m.display.refused().contains(&Access::R("dpu", DIRQ0_LOCKUNLOCK, 0)));
}

/// As the board after 211ed16a: the sequence complete never shows in the
/// common-control `IRQ_INTERRUPTSTATUS0`. A down that waited there (or on
/// anything but DISPIRQ0) would time out; this one completes, and the
/// model's sequence needs the stop to have come while FrameGen0 ran.
#[test]
fn the_sequence_complete_is_only_in_the_display_interrupt_block() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    // before the stop neither word has it
    assert_eq!(r.m.read32(dm::DPU + DIRQ0_STATUS0 as usize) & SEQ_BIT, 0);
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    let dlog = r.m.display.log();
    assert!(dlog.iter().any(|a| matches!(a, Access::R("dpu", DIRQ0_STATUS0, v) if v & SEQ_BIT != 0)));
    assert!(!dlog.iter().any(|a| matches!(a, Access::R("dpu", COMCTRL_STATUS0, v) if v & SEQ_BIT != 0)));
}

/// The success line names the time waited and the frame counter values.
#[test]
fn a_stop_that_succeeds_logs_the_wait_and_the_frame_counter() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.env.lines.borrow_mut().clear();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    let lines = r.env.lines.borrow();
    let i = lines.iter().position(|l| l.contains("FrameGen0 stopped after")).expect("a success line");
    assert!(lines[i].contains(" us (") && lines[i].ends_with(" polls)"), "{}", lines[i]);
    assert!(lines[i + 1].starts_with("verdin-imx95 X12: frame counter "), "{}", lines[i + 1]);
    assert!(lines[i + 2].starts_with("verdin-imx95 X12: FGTIMESTAMP 0x"), "{}", lines[i + 2]);
}

/// The up the down fixes before vi95-down-latch-fix ran: `display::prepare`,
/// the LDB, `display::start` and the backlight, with no
/// `DOMAINMASK_EXTDST0_STATIC` write (it reads 0x0, as the board read it).
/// `dpu::configure` writes the master bit now (vi95-fgdisable-fix), so the
/// word is put back to 0x0 after the prepare.
fn old_up(r: &mut Rig, cfg: &Config) -> display::Stream0 {
    let env = &r.env;
    let mut delay = |us: u32| env.busy_wait_us(us);
    let p = display::prepare(&mut r.sm, &r.m, &cfg.display, &cfg.stream, &mut delay).unwrap();
    r.m.write32(dm::DPU + EXTDST0_STATIC as usize, 0);
    crate::soc::imx95::ldb::up(&r.m, cfg.ldb, &crate::soc::imx95::ldb::words(&p.mode, cfg.ldb_form), &mut delay);
    let stream = display::start(&r.m, &cfg.display, &p, &mut delay).unwrap();
    lv::backlight_on(&mut r.sm, &r.m, cfg).unwrap();
    stream
}

const EXTDST0_STATIC: u32 = 0x2020;
const DISPLAY_STATIC: u32 = 0x201c;

/// `is_display_master`, restated from NXP's `dpu95.h:44` (`EXTDST_MASTER`).
#[test]
fn the_master_bit_is_bit_15_of_extdst0_static() {
    assert_eq!(lv::EXTDST_MASTER, 0x8000);
    assert_eq!(
        (dpu::DOMAINMASK_EXTDST0_STATIC, dpu::DOMAINMASK_SEERIS_DISPLAY_STATIC),
        (EXTDST0_STATIC, DISPLAY_STATIC)
    );
    assert_eq!(lv::FRAME_CHECK_US, 50_000);
}

/// The model as vi95-down-board-check3 saw the board: after the old up the
/// disable does not latch. `FGENABLE` reads 0, `FGENSTS` 1, the counter
/// moves, no sequence complete in 1 s: the down returns the timeout
/// (-ETIMEDOUT at the C entry) and says the counter did not stop.
#[test]
fn the_old_sequence_without_the_display_master_times_out_with_a_moving_counter() {
    let mut r = rig();
    let cfg = Config::verdin(FB);
    let stream = old_up(&mut r, &cfg);
    assert_eq!(r.m.display.peek("dpu", EXTDST0_STATIC), 0);
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut r.sm, &r.m, &r.env, &cfg, &stream).unwrap_err();
    let Error::SeqTimeout { wait, fg, .. } = e else { panic!("{e:?}") };
    assert_eq!((fg.fgenable, fg.fgensts), (0, 1));
    assert_eq!(wait.irq & SEQ_BIT, 0);
    assert!(!wait.frozen() && wait.frames() > 0, "{wait:?}");
    let lines = r.env.lines.borrow();
    for l in [
        "verdin-imx95 X12: EXTDST0_STATIC 0x00000000 DISPLAY_STATIC 0x00000000 before the stop",
        "verdin-imx95 X12: ExtDst0 is not the display master: the disable will not latch",
        "verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1",
        "verdin-imx95 X12: moving: FrameGen0 still runs frames",
        "verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC 0x00000000",
    ] {
        assert!(lines.iter().any(|x| x == l), "no {l:?} in {lines:?}");
    }
    let last = lines.last().unwrap();
    assert!(last.starts_with("verdin-imx95 X12: frame counter NOT stopped: frame "), "{lines:?}");
    assert!(last.ends_with(" in 50000 us"), "{lines:?}");
    for l in lines.iter() {
        assert!(l.len() < lv::DIAG_LINE_MAX, "{} characters: {l}", l.len());
    }
    // the LDB and the power stay on
    assert!(r.sm.sm.borrow().on(13));
}

/// The new up makes ExtDst0 the display master (0x8000 at DPU + 0x2020, 0
/// at + 0x201C) in `display::prepare` (`dpu::configure`, after the
/// interleaver) and before the LDB, reads both
/// back; the down then latches: the sequence completes, FGENSTS stops,
/// the counter stands, and everything goes down.
#[test]
fn the_new_sequence_makes_extdst0_the_master_and_the_disable_latches() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    let log = &r.log;
    let master = pos(log, &Ev::W(dm::DPU + EXTDST0_STATIC as usize, 0x8000));
    let disp = pos(log, &Ev::W(dm::DPU + DISPLAY_STATIC as usize, 0));
    let il = pos(log, &Ev::W(dm::IL, 0x600));
    let gates = pos(log, &Ev::W(dm::LDB, 0x14));
    let fg = pos(log, &Ev::W(FGENABLE, 1));
    assert!(il < master && master < disp && disp < gates && gates < fg);
    assert!(r.env.lines.borrow().contains(
        &"verdin-imx95 X12: EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 after the write".to_string()
    ));
    r.env.lines.borrow_mut().clear();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    let lines = r.env.lines.borrow();
    let before = lines
        .iter()
        .position(|l| l == "verdin-imx95 X12: EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 before the stop")
        .expect("the read-back before the stop");
    let stop = lines.iter().position(|l| l.contains("FGENABLE 0, then the FGSLR token")).unwrap();
    assert!(before < stop, "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("verdin-imx95 LVDS down: SeqComplete0 after ")), "{lines:?}");
    let i =
        lines.iter().position(|l| l.starts_with("verdin-imx95 X12: frame counter stopped: frame ")).expect("{lines:?}");
    assert!(lines[i].ends_with(" over 50000 us"), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("not the display master") || l.contains("NOT stopped")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("verdin-imx95 X12: FrameGen0 stopped after ")), "{lines:?}");
    // the counter line comes while the pixel clock still runs: before the
    // LDB gate
    assert!(pos(log, &Ev::Wait(lv::FRAME_CHECK_US)) < pos(log, &Ev::W(dm::LDB, 0x1E)));
    assert!(!sm.sm.borrow().on(13) && !sm.sm.borrow().enabled(38));
    assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());
}

/// The model's latch on its own: the same stop with and without the master
/// bit, and `FGENABLE` = 1 ends a run that did not latch.
#[test]
fn the_models_disable_latches_only_with_the_master_bit() {
    for master in [false, true] {
        let mut r = rig();
        let cfg = Config::verdin(FB);
        old_up(&mut r, &cfg);
        let a = |off: u32| dm::DPU + off as usize;
        if master {
            r.m.write32(a(EXTDST0_STATIC), 0x8000);
        }
        r.m.write32(a(FGENABLE_OFF), 0);
        let t0 = r.m.read32(a(0x2b_0098));
        let t1 = r.m.read32(a(0x2b_0098));
        let seq = (0..5).any(|_| r.m.read32(a(DIRQ0_STATUS0)) & SEQ_BIT != 0);
        let ensts = r.m.read32(a(0x2b_0094));
        assert_eq!((t0 != t1, seq, ensts), (!master, master, u32::from(!master)), "master {master}");
        // a FrameGen0 that ran on is started again and stopped properly
        r.m.write32(a(FGENABLE_OFF), 1);
        r.m.write32(a(EXTDST0_STATIC), 0x8000);
        r.m.write32(a(FGENABLE_OFF), 0);
        let t0 = r.m.read32(a(0x2b_0098));
        assert_eq!(r.m.read32(a(0x2b_0098)), t0);
    }
    // without the fault the old model holds (the other display paths)
    let mut r = rig();
    r.m.display.faults.master_needed = false;
    let cfg = Config::verdin(FB);
    let stream = old_up(&mut r, &cfg);
    display_down(&mut r.sm, &r.m, &r.env, &cfg, &stream).unwrap();
}

/// `DOMAINMASK_MASKLOCKSTATUS` (`PERI_DISPLAY_SEERIS.h`, offset 0x2004),
/// FrameGen0's `FGSTCTRL` (0x2B0008) and `FGENSTS` (0x2B0094), restated.
const DM_LOCKSTATUS: u32 = 0x2004;
const FGSTCTRL_OFF: u32 = 0x2b_0008;
const FGENSTS_OFF: u32 = 0x2b_0094;
/// `FGSLR` (0x2B0090, write-only) and `FGSTCTRL.Force_Disable` (bit 30),
/// restated from `PERI_DISPLAY_SEERIS.h:1741` and `:22742`.
const FGSLR_OFF: u32 = 0x2b_0090;
const FORCE_DISABLE: u32 = 1 << 30;

/// The disable sequence vi95-fgdisable-study chose, in the display blocks'
/// own log: the DomainMask lock and the master bit read (ExtDst0 the
/// master, written in the up's `dpu::configure`), `FGENABLE`, `FGENSTS` and
/// `FGSTCTRL` read before the stop, `FGENABLE` = 0 and the `FGSLR` token as
/// the two writes, then the three words read back at once, all before the
/// first DISPIRQ0 poll and long before the LDB's clocks are gated
/// (`LVDS_PHY_CLOCK_CONTROL` = 0x1E). No `FGSTCTRL` write when the token
/// path stopped it, and `FGSLR` (write-only) never read.
#[test]
fn the_disable_is_fgenable_0_read_back_at_once_before_the_ldb_gate() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    // the up wrote the master in the prepare, before the LDB and FrameGen0
    let ulog = r.m.display.log();
    let uat = |a: Access| ulog.iter().position(|x| *x == a).unwrap_or_else(|| panic!("{a:?} not in the log"));
    let master = uat(Access::W("dpu", EXTDST0_STATIC, 0x8000));
    assert!(master < uat(Access::W("dpu", DISPLAY_STATIC, 0)), "{ulog:?}");
    assert!(master < uat(Access::W("ldb", 0x0, 0x14)) && master < uat(Access::W("dpu", FGENABLE_OFF, 1)));
    r.m.display.clear_log();
    r.env.lines.borrow_mut().clear();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    let dlog = r.m.display.log();
    let fg_off = dlog.iter().position(|x| *x == Access::W("dpu", FGENABLE_OFF, 0)).unwrap();
    let gate = dlog.iter().position(|x| *x == Access::W("ldb", 0x0, 0x1E)).unwrap();
    let first_poll = dlog.iter().position(|x| matches!(x, Access::R("dpu", DIRQ0_STATUS0, _))).unwrap();
    let offs: Vec<(char, u32)> = dlog[fg_off - 6..fg_off + 5]
        .iter()
        .map(|a| match *a {
            Access::R(_, o, _) => ('R', o),
            Access::W(_, o, _) => ('W', o),
        })
        .collect();
    assert_eq!(
        offs,
        [
            ('R', DM_LOCKSTATUS),
            ('R', EXTDST0_STATIC),
            ('R', DISPLAY_STATIC),
            ('R', FGENABLE_OFF),
            ('R', FGENSTS_OFF),
            ('R', FGSTCTRL_OFF),
            ('W', FGENABLE_OFF),
            ('W', FGSLR_OFF),
            ('R', FGENABLE_OFF),
            ('R', FGENSTS_OFF),
            ('R', FGSTCTRL_OFF),
        ],
        "{dlog:?}"
    );
    assert!(matches!(dlog[fg_off - 5], Access::R(_, _, v) if v & 0x8000 != 0), "{dlog:?}");
    assert!(fg_off + 4 < first_poll && first_poll < gate, "{dlog:?}");
    // the two FrameGen0 writes before the gate: FGENABLE 0, the token; no
    // FGSTCTRL write; FGSLR never read
    let fg_writes: Vec<&Access> =
        dlog[..gate].iter().filter(|a| matches!(a, Access::W("dpu", 0x2b_0000..=0x2b_ffff, _))).collect();
    assert_eq!(fg_writes, [&Access::W("dpu", FGENABLE_OFF, 0), &Access::W("dpu", FGSLR_OFF, 1)], "{dlog:?}");
    assert!(!dlog.iter().any(|a| matches!(a, Access::W("dpu", FGSTCTRL_OFF, _))), "{dlog:?}");
    assert!(!dlog.iter().any(|a| matches!(a, Access::R("dpu", FGSLR_OFF, _))), "{dlog:?}");
    // its lines follow the FGENABLE line, under DIAG_LINE_MAX
    let lines = r.env.lines.borrow();
    let i = lines.iter().position(|l| l == "verdin-imx95 LVDS down: FGENABLE 0, then the FGSLR token").unwrap();
    assert_eq!(lines[i + 1], "verdin-imx95 X12: FGSLR token written");
    assert_eq!(lines[i + 2], "verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x0 FGSTCTRL 0x00000001");
    assert_eq!(lines[i - 1], "verdin-imx95 X12: before the stop FGENSTS 0x1 FGSTCTRL 0x00000001");
    assert_eq!(lines[i - 3], "verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x0: unlocked");
    for l in lines.iter() {
        assert!(l.len() < lv::DIAG_LINE_MAX, "{} characters: {l}", l.len());
    }
    assert!(!sm.sm.borrow().on(13) && !sm.sm.borrow().enabled(38));
    assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());
}

/// A DomainMask block that reads locked is named, with what it means for
/// the master write, before the stop.
#[test]
fn a_locked_domainmask_is_reported_before_the_stop() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.lock_domainmask();
    r.env.lines.borrow_mut().clear();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    let lines = r.env.lines.borrow();
    let i =
        lines.iter().position(|l| l == "verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x1: locked").expect("{lines:?}");
    assert_eq!(lines[i + 1], "verdin-imx95 X12: DOMAINMASK is locked: its writes (the master bit) are not taken");
    assert!(lines[i + 2].starts_with("verdin-imx95 X12: EXTDST0_STATIC 0x00008000 "), "{lines:?}");
    // the master write is refused when the lock is there before the up
    let r = rig();
    let mut sm = r.sm;
    r.m.display.lock_domainmask();
    assert!(display_up(&mut sm, &r.m, &r.env, &cfg).is_err());
    assert!(r.m.display.refused().contains(&Access::W("dpu", EXTDST0_STATIC, 0x8000)));
    assert!(r.env.lines.borrow().iter().any(|l| l.contains("ExtDst0 is not the display master")));
}

/// A disable that did not take (`FGENABLE` still 1) gets an error line
/// after the values.
#[test]
fn an_fgenable_that_reads_1_after_the_disable_is_an_error_line() {
    let r = rig();
    lv::log_disable_reads(&r.env, &dpu::DisableReads { fgenable: 1, fgensts: 1, fgstctrl: 1 });
    assert_eq!(
        *r.env.lines.borrow(),
        [
            "verdin-imx95 X12: after the disable FGENABLE 1 FGENSTS 0x1 FGSTCTRL 0x00000001",
            "verdin-imx95 X12: FGENABLE still reads 1: the disable write was not taken",
        ]
    );
}

/// The new FrameGen0 words against the generated register table and the
/// restated offsets: `FGSTCTRL` 0x2B0008 with `ShdEn` bit 0 and
/// `Force_Disable` bit 30, `FGSLR` 0x2B0090 with `ShdTokGen` bit 0,
/// `FGENSTS` 0x2B0094 with `EnSts` bit 0.
#[test]
fn the_fg_stop_words_match_the_header() {
    use crate::soc::imx95::regs::display_seeris as h;
    use lv::fg_stop as f;
    assert_eq!((f::FGSTCTRL, f::FGSLR, f::FGENSTS), (FGSTCTRL_OFF, FGSLR_OFF, FGENSTS_OFF));
    assert_eq!(
        (f::FGSTCTRL, f::FGSLR, f::FGENSTS),
        (h::DISENG_FRAMEGEN0_FGSTCTRL, h::DISENG_FRAMEGEN0_FGSLR, h::DISENG_FRAMEGEN0_FGENSTS)
    );
    assert_eq!(f::FORCE_DISABLE, FORCE_DISABLE);
    assert_eq!(f::FORCE_DISABLE, h::diseng_framegen0_fgstctrl::FORCE_DISABLE_MASK);
    assert_eq!(f::SHDEN, h::diseng_framegen0_fgstctrl::SHDEN_MASK);
    assert_eq!(f::SHDTOKGEN, h::diseng_framegen0_fgslr::SHDTOKGEN_MASK);
    assert_eq!(f::ENSTS, h::diseng_framegen0_fgensts::ENSTS_MASK);
    // the fallback's wait: six frames at 60 Hz
    assert_eq!(lv::FORCE_STOP_BUDGET_US, 100_000);
}

/// The model on its own, after an up (ExtDst0 the master): under
/// `Takes::Token` an `FGENABLE` = 0 alone keeps FrameGen0 running
/// (`FGENSTS` 1, the counter moving, no sequence complete); the `FGSLR`
/// token then stops it (the counter stands, `FGENSTS` 0, the sequence
/// complete sets). Under `Takes::Force` the token does nothing and
/// `Force_Disable` stops it; under `Takes::Never` neither does.
#[test]
fn the_models_disable_without_the_token_runs_on_and_the_token_stops_it() {
    let a = |off: u32| dm::DPU + off as usize;
    let ts = |r: &Rig| r.m.read32(a(0x2b_0098));
    let seq = |r: &Rig| (0..5).any(|_| r.m.read32(a(DIRQ0_STATUS0)) & SEQ_BIT != 0);
    for takes in [Takes::Token, Takes::Force, Takes::Never] {
        let mut r = rig();
        r.m.display.faults.disable_takes = takes;
        let cfg = Config::verdin(FB);
        display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
        assert_eq!(r.m.display.peek("dpu", EXTDST0_STATIC), 0x8000);
        r.m.write32(a(FGENABLE_OFF), 0);
        let t0 = ts(&r);
        assert_ne!(ts(&r), t0, "{takes:?}: the counter moves without the token");
        assert_eq!(r.m.read32(a(FGENSTS_OFF)), 1, "{takes:?}");
        assert_eq!(r.m.read32(a(FGENABLE_OFF)), 0, "{takes:?}");
        assert!(!seq(&r), "{takes:?}: no sequence complete without the token");
        // the token
        r.m.write32(a(FGSLR_OFF), 1);
        let t0 = ts(&r);
        let token_stops = ts(&r) == t0;
        assert_eq!(token_stops, takes == Takes::Token, "{takes:?}");
        assert_eq!(r.m.read32(a(FGENSTS_OFF)), u32::from(!token_stops), "{takes:?}");
        assert_eq!(seq(&r), token_stops, "{takes:?}");
        // Force_Disable
        r.m.write32(a(FGSTCTRL_OFF), r.m.read32(a(FGSTCTRL_OFF)) | FORCE_DISABLE);
        let t0 = ts(&r);
        let stopped = ts(&r) == t0;
        assert_eq!(stopped, takes != Takes::Never, "{takes:?}");
        assert_eq!(r.m.read32(a(FGENSTS_OFF)), u32::from(!stopped), "{takes:?}");
        assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());
    }
    // the token does nothing while FGENABLE reads 1
    let mut r = rig();
    r.m.display.faults.disable_takes = Takes::Token;
    display_up(&mut r.sm, &r.m, &r.env, &Config::verdin(FB)).unwrap();
    r.m.write32(a(FGSLR_OFF), 1);
    let t0 = ts(&r);
    assert_ne!(ts(&r), t0);
    assert_eq!(r.m.read32(a(FGENSTS_OFF)), 1);
}

/// One down after an up with FrameGen0 taking its disable as `takes` says:
/// the result, the lines from the `before the stop` FGENSTS line on, and
/// the rig.
fn down_with(takes: Takes) -> (Result<(), Error>, Vec<String>, Rig) {
    let mut r = rig();
    r.m.display.faults.disable_takes = takes;
    if takes != Takes::Write {
        // as the board: no sequence complete until the disable takes
        r.m.display.seq_after = Some(1);
    }
    let cfg = Config::verdin(FB);
    let up = display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
    r.env.lines.borrow_mut().clear();
    r.log.borrow_mut().clear();
    r.m.display.clear_log();
    let res = display_down(&mut r.sm, &r.m, &r.env, &cfg, &up.stream);
    let lines = r.env.lines.borrow().clone();
    let i = lines.iter().position(|l| l.starts_with("verdin-imx95 X12: before the stop FGENSTS ")).expect("the line");
    (res, lines[i..].to_vec(), r)
}

/// The token path stops a FrameGen0 that takes the disable only with the
/// token: `FGENABLE` = 0, the token, the sequence complete, `FGENSTS` 0;
/// no `FGSTCTRL` write; the LDB and the power go; the lines a board check
/// greps.
#[test]
fn a_disable_that_needs_the_token_is_stopped_by_the_token() {
    let (res, lines, r) = down_with(Takes::Token);
    res.unwrap();
    let log = r.log.borrow();
    let fg_off = log.iter().position(|e| *e == Ev::W(FGENABLE, 0)).unwrap();
    assert_eq!(log[fg_off + 1], Ev::W(FGSLR, 1));
    assert!(!log.iter().any(|e| matches!(*e, Ev::W(a, _) if a == FGSTCTRL)), "{log:?}");
    drop(log);
    assert_eq!(
        lines[..9],
        [
            "verdin-imx95 X12: before the stop FGENSTS 0x1 FGSTCTRL 0x00000001",
            "verdin-imx95 LVDS down: FGENABLE 0, then the FGSLR token",
            "verdin-imx95 X12: FGSLR token written",
            "verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x0 FGSTCTRL 0x00000001",
            "verdin-imx95 LVDS down: waiting up to 1000000 us for SeqComplete0",
            "verdin-imx95 LVDS down: polling DISPIRQ0 at DPU+0x38102c bit 20",
            "verdin-imx95 LVDS down: SeqComplete0 after 0 us (1 polls)",
            "verdin-imx95 X12: after the token FGENSTS 0x0 FGSTCTRL 0x00000001",
            "verdin-imx95 X12: FrameGen0 stopped by token",
        ],
        "{lines:?}"
    );
    assert!(lines[9].starts_with("verdin-imx95 LVDS down: frame ") && lines[9].ends_with(", FGENSTS stopped"));
    assert!(lines.iter().any(|l| l.starts_with("verdin-imx95 X12: frame counter stopped: frame ")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("verdin-imx95 X12: FrameGen0 stopped after ")), "{lines:?}");
    assert!(!r.sm.sm.borrow().on(13) && !r.sm.sm.borrow().enabled(38));
    assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());
}

/// The token does not stop it, Force_Disable does: no sequence complete in
/// the 1 s, `FGENSTS` still 1, `FGSTCTRL` read and written with bit 30
/// (the other bits kept), `FGENSTS` 0; then the LDB and the power go.
#[test]
fn a_disable_the_token_does_not_take_falls_back_to_force_disable() {
    let (res, lines, r) = down_with(Takes::Force);
    res.unwrap();
    let log = r.log.borrow();
    let token = pos(&r.log, &Ev::W(FGSLR, 1));
    let force = pos(&r.log, &Ev::W(FGSTCTRL, 0x4000_0001));
    let gate = pos(&r.log, &Ev::W(dm::LDB, 0x1E));
    assert!(token < force && force < gate, "{log:?}");
    // the 1 s of the sequence wait went by before the fallback
    let waited: u32 = log[..force]
        .iter()
        .filter_map(|e| match e {
            Ev::Wait(us) => Some(*us),
            _ => None,
        })
        .sum();
    assert_eq!(waited, lv::SEQ_COMPLETE_BUDGET_US);
    drop(log);
    let i = lines.iter().position(|l| l.contains("no SeqComplete0 in 1000000 us")).expect("{lines:?}");
    assert!(lines[i].starts_with("verdin-imx95 LVDS down: no SeqComplete0 in 1000000 us: COMCTRL 0x"), "{lines:?}");
    assert_eq!(
        lines[i + 1..i + 6],
        [
            "verdin-imx95 X12: after the token FGENSTS 0x1 FGSTCTRL 0x00000001",
            "verdin-imx95 X12: FGENSTS still set after the token: FGSTCTRL Force_Disable",
            "verdin-imx95 X12: FGSTCTRL 0x00000001 -> 0x40000001 (Force_Disable)",
            "verdin-imx95 X12: after the force FGENSTS 0x0 FGSTCTRL 0x40000001",
            "verdin-imx95 X12: FrameGen0 stopped by force",
        ],
        "{lines:?}"
    );
    assert!(lines[i + 6].starts_with("verdin-imx95 LVDS down: frame ") && lines[i + 6].ends_with(", FGENSTS stopped"));
    assert!(lines.iter().any(|l| l.starts_with("verdin-imx95 X12: frame counter stopped: frame ")), "{lines:?}");
    assert!(!r.sm.sm.borrow().on(13) && !r.sm.sm.borrow().enabled(38));
    assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());
}

/// Nothing stops it (as the board at f3c96af4): the token, the fallback,
/// `FrameGen0 not stopped`, the timeout's report; no LDB register written,
/// the power left on.
#[test]
fn a_disable_nothing_takes_is_not_stopped_and_times_out() {
    let (res, lines, r) = down_with(Takes::Never);
    assert!(matches!(res, Err(Error::SeqTimeout { .. })), "{res:?}");
    let log = r.log.borrow();
    let force = pos(&r.log, &Ev::W(FGSTCTRL, 0x4000_0001));
    assert!(pos(&r.log, &Ev::W(FGSLR, 1)) < force);
    assert!(!log.iter().any(|e| matches!(*e, Ev::W(a, _) if (dm::LDB..dm::LDB + 0x1_0000).contains(&a))));
    drop(log);
    let i = lines.iter().position(|l| l.contains("no SeqComplete0 in 1000000 us")).expect("{lines:?}");
    assert_eq!(
        lines[i + 1..i + 9],
        [
            "verdin-imx95 X12: after the token FGENSTS 0x1 FGSTCTRL 0x00000001",
            "verdin-imx95 X12: FGENSTS still set after the token: FGSTCTRL Force_Disable",
            "verdin-imx95 X12: FGSTCTRL 0x00000001 -> 0x40000001 (Force_Disable)",
            "verdin-imx95 X12: after the force FGENSTS 0x1 FGSTCTRL 0x40000001",
            "verdin-imx95 X12: FrameGen0 not stopped",
            "verdin-imx95 LVDS down: FGCHSTAT 0x100",
            "verdin-imx95 LVDS down: the LDB and the power stay on",
            "verdin-imx95 X12: no SeqComplete0 after 1000000 us (10001 polls)",
        ],
        "{lines:?}"
    );
    assert!(lines.last().unwrap().starts_with("verdin-imx95 X12: frame counter NOT stopped: frame "), "{lines:?}");
    for l in &lines {
        assert!(l.len() < lv::DIAG_LINE_MAX, "{} characters: {l}", l.len());
    }
    assert!(r.sm.sm.borrow().on(13) && r.sm.sm.borrow().enabled(38));
}
