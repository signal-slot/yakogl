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
use crate::model_imx95_display::{self as dm, Access, Display, StopsOn};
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
/// FrameGen0's `FGSTCTRL` and its `Force_Disable` (bit 30), restated from
/// `PERI_DISPLAY_SEERIS.h`.
const FGSTCTRL: usize = dm::DPU + 0x2b_0008;
const FORCE_DISABLE: u32 = 1 << 30;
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

/// The down's order (c1): the backlight off, then FrameGen0's stop
/// (`FGSTCTRL` with `Force_Disable` set, then `FGENABLE` 0), FrameGen0
/// read stopped, and only then the LDB (PHY off, `LVDS_PHY_CLOCK_CONTROL`
/// 0x1E), the pixel link, the LDB PLL and DISPLAY.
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
    let force = pos(log, &Ev::W(FGSTCTRL, FORCE_DISABLE | 1));
    let fg_off = pos(log, &Ev::W(FGENABLE, 0));
    let phy_off = pos(log, &Ev::W(dm::LDB + 0x8, 0));
    let gate = pos(log, &Ev::W(dm::LDB, 0x1E));
    let pl_off = pos(log, &Ev::W(dm::CSR + 0x8, 0x2));
    let pll_off = pos(log, &Ev::Scmi(scmi::PROTO_CLOCK, scmi::CLOCK_CONFIG_SET, vec![37, 0, 0]));
    let pd_off = pos(log, &Ev::Scmi(scmi::PROTO_POWER, scmi::POWER_STATE_SET, vec![0, 13, 0x4000_0000]));
    // FrameGen0 stops before any LDB register is touched
    assert!(en_off < tpm_off && tpm_off < force && force + 1 == fg_off && fg_off < phy_off);
    assert!(phy_off < gate && gate < pl_off);
    assert!(pl_off < pll_off && pll_off < pd_off);
    // no FGSLR shadow token while FrameGen0 stops
    assert!(!log.borrow()[..gate].contains(&Ev::W(FGSLR, 1)));
    // in the display blocks' own log (reads too): Force_Disable, FGENABLE
    // 0, the FGENSTS read that says stopped, then the LDB's first write
    // and its gate
    let dlog = r.m.display.log();
    let at = |a: Access| dlog.iter().position(|x| *x == a).unwrap_or_else(|| panic!("{a:?} not in the log"));
    let force = at(Access::W("dpu", FGSTCTRL_OFF, FORCE_DISABLE | 1));
    let fg_off = at(Access::W("dpu", FGENABLE_OFF, 0));
    let first_ldb = dlog.iter().position(|x| matches!(x, Access::W("ldb", ..))).unwrap();
    let gate = at(Access::W("ldb", 0x0, 0x1E));
    // the frame counter is read twice before the LDB: when the wait starts
    // and when it ends (FGENSTS read 0 at the first poll, no window)
    let ts: Vec<usize> =
        dlog.iter().enumerate().filter(|(_, x)| matches!(x, Access::R("dpu", 0x2b_0098, _))).map(|(i, _)| i).collect();
    let before: Vec<usize> = ts.into_iter().filter(|&i| i < first_ldb).collect();
    assert_eq!(before.len(), 2, "{dlog:?}");
    // the wait's FGENSTS read that says stopped, between the two
    let stopped = before[0] + dlog[before[0]..].iter().position(|x| *x == Access::R("dpu", FGENSTS_OFF, 0)).unwrap();
    assert!(force < fg_off && fg_off < before[0] && stopped < before[1], "{dlog:?}");
    assert!(before[1] < first_ldb && first_ldb < gate, "{dlog:?}");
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

/// When `FGENSTS` never reads stopped but the counter stands, the down's
/// wait judges FrameGen0 stopped at the end of its second window, the LDB
/// goes down, and `display::stop`'s own `FGENSTS` wait then fails: that
/// error comes back and the display's power stays on.
#[test]
fn a_frame_gen_that_never_stops_still_brings_the_ldb_down_and_returns_not_stopped() {
    let mut r = rig();
    r.m.display.faults.ensts_stuck = true;
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.log.borrow_mut().clear();
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::Display(display::Error::NotStopped(fg)) = e else { panic!("{e:?}") };
    // the second wait ran the whole 1 s and the error carries the counter
    let w = fg.stop.expect("the frame counter is in the error");
    assert_eq!(w.waited_us, display::STOP_WAIT_US);
    assert!(w.frozen(), "{w:?}");
    assert!(r.log.borrow().contains(&Ev::W(dm::LDB, 0x1E)));
    assert!(sm.sm.borrow().on(13));
    let lines = r.env.lines.borrow();
    assert!(
        lines.contains(&"verdin-imx95 X12: FrameGen0 stopped after 100000 us (1001 polls): counter still".to_string()),
        "{lines:?}"
    );
}

/// The down's DISPIRQ0 handling, in Linux's `dpu95_crtc_disable` order
/// around the stop: a stale bit cleared and the event enabled, then
/// `FGSTCTRL.Force_Disable` and `FGENABLE` = 0 with no `FGSLR` token, the
/// wait on FrameGen0 itself (not on the common-control word), the status
/// read once at the wait's end (bit 20 seen here), cleared, the event
/// masked again, and only then the LDB's clocks gated. The lines in order.
#[test]
fn down_reads_the_sequence_complete_after_the_stop_and_gates_the_ldb_last() {
    let r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.log.borrow_mut().clear();
    r.m.display.clear_log();
    r.env.lines.borrow_mut().clear();
    display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    assert_eq!(lv::SEQ_COMPLETE0, SEQ_BIT);
    assert_eq!(lv::DISP_IRQ0 + lv::disp_irq::INTERRUPTSTATUS0, DIRQ0_STATUS0);

    let dlog = r.m.display.log();
    let at = |a: Access| dlog.iter().position(|x| *x == a).unwrap_or_else(|| panic!("{a:?} not in the log"));
    let cleared = at(Access::W("dpu", DIRQ0_CLEAR0, SEQ_BIT));
    let enabled = at(Access::W("dpu", DIRQ0_ENABLE0, SEQ_BIT));
    let force = at(Access::W("dpu", FGSTCTRL_OFF, FORCE_DISABLE | 1));
    let fg_off = at(Access::W("dpu", FGENABLE_OFF, 0));
    let masked = at(Access::W("dpu", DIRQ0_ENABLE0, 0));
    let gate = at(Access::W("ldb", 0x0, 0x1E));
    let seen = dlog.iter().position(|x| matches!(x, Access::R("dpu", DIRQ0_STATUS0, v) if v & SEQ_BIT != 0)).unwrap();
    let reclear = dlog.iter().rposition(|a| *a == Access::W("dpu", DIRQ0_CLEAR0, SEQ_BIT)).unwrap();
    assert!(cleared < enabled && enabled < force && force < fg_off, "{dlog:?}");
    assert!(fg_off < seen && seen < reclear && reclear < masked && masked < gate, "{dlog:?}");
    // one status read before the gate, no token, the common-control word
    // not read
    let reads = dlog[..gate].iter().filter(|a| matches!(a, Access::R("dpu", DIRQ0_STATUS0, _))).count();
    assert_eq!(reads, 1, "{dlog:?}");
    assert!(!dlog[fg_off..gate].contains(&Access::W("dpu", 0x2b_0090, 1)), "{dlog:?}");
    assert!(!dlog[fg_off..gate].iter().any(|a| matches!(a, Access::R("dpu", COMCTRL_STATUS0, _))), "{dlog:?}");
    assert_eq!(r.m.display.peek("dpu", DIRQ0_STATUS0) & SEQ_BIT, 0);
    let lines = r.env.lines.borrow();
    // the model's FrameGen0 reads stopped at once (the board reads FGENSTS
    // 0x1 right after the disable: its running frame ends first)
    assert_eq!(
        lines[..9],
        [
            "verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked",
            "verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)",
            "verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x0: unlocked",
            "verdin-imx95 X12: EXTDST0_STATIC 0x00008000 DISPLAY_STATIC 0x00000000 before the stop",
            "verdin-imx95 LVDS down: FGSTCTRL Force_Disable, FGENABLE 0",
            "verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x0 FGSTCTRL 0x40000001",
            "verdin-imx95 LVDS down: waiting up to 1000000 us for FGENSTS 0 or a still counter",
            "verdin-imx95 LVDS down: SeqComplete0 seen",
            "verdin-imx95 X12: FrameGen0 stopped after 0 us (1 polls): FGENSTS 0",
        ]
    );
    assert!(lines[9].starts_with("verdin-imx95 X12: frame counter "), "{lines:?}");
    assert!(lines[10].starts_with("verdin-imx95 X12: FGTIMESTAMP 0x"), "{lines:?}");
    assert_eq!(lines.len(), 11, "{lines:?}");
    drop(lines);
    assert!(!sm.sm.borrow().on(13) && !sm.sm.borrow().enabled(38));
    assert!(r.m.display.refused().is_empty());
}

/// FrameGen0 never stops, not even under `Force_Disable` (the model's
/// `Never`): no `FGENSTS` 0 and the counter moving in every window over the
/// whole 1 s. The down returns `FgRunning` with that wait, writes no LDB
/// register after the stop, and leaves the LDB's clocks ungated and the
/// display's power on (c1).
#[test]
fn a_frame_gen_that_never_stops_returns_fg_running_and_leaves_the_ldb_clocks_on() {
    for (seq_after, stuck, stops) in [(None, false, StopsOn::Never), (Some(1), true, StopsOn::Disable)] {
        let mut r = rig();
        let mut sm = r.sm;
        let cfg = Config::verdin(FB);
        r.m.display.faults.fg_stuck = stuck;
        let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
        r.m.display.seq_after = seq_after;
        r.m.display.stops_on = stops;
        r.log.borrow_mut().clear();
        r.env.lines.borrow_mut().clear();
        let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
        let Error::FgRunning { wait, fg } = e else { panic!("{e:?}") };
        assert_eq!(wait.waited_us, display::STOP_WAIT_US);
        assert_eq!(wait.polls, display::STOP_WAIT_US / dpu::POLL_STEP_US + 1);
        assert!(!wait.frozen() && !wait.still && wait.frames() > 0, "{wait:?}");
        assert_eq!((fg.fgenable, fg.fgensts), (0, 1));
        // the event is masked again on the way out
        assert_eq!(r.m.display.peek("dpu", DIRQ0_ENABLE0), 0);
        let log = r.log.borrow();
        let waited: u32 = log
            .iter()
            .filter_map(|e| match e {
                Ev::Wait(us) => Some(*us),
                _ => None,
            })
            .sum();
        assert_eq!(waited, display::STOP_WAIT_US);
        // FrameGen0 was told to stop; no LDB register was written after it
        let fg_off = log.iter().position(|e| *e == Ev::W(FGENABLE, 0)).unwrap();
        assert!(!log[fg_off..].iter().any(|e| matches!(*e, Ev::W(a, _) if (dm::LDB..dm::LDB + 0x1_0000).contains(&a))));
        drop(log);
        // the LDB still reads as the up left it (`ldb::up`: 0x14, not gated)
        assert_eq!(r.m.display.peek("ldb", 0x0), 0x14);
        assert!(sm.sm.borrow().on(13) && sm.sm.borrow().enabled(38));
        let lines = r.env.lines.borrow();
        let seen = if seq_after.is_some() { "seen" } else { "not seen" };
        let i = lines.iter().position(|l| *l == format!("verdin-imx95 LVDS down: SeqComplete0 {seen}")).unwrap();
        assert_eq!(
            lines[i + 1],
            "verdin-imx95 LVDS down: FrameGen0 not stopped: the LDB and the power stay on",
            "{lines:?}"
        );
        assert!(lines[i + 2].starts_with("verdin-imx95 LVDS down: FGCHSTAT 0x"), "{lines:?}");
        assert_eq!(lines[i + 3], "verdin-imx95 X12: FrameGen0 still running after 1000000 us (10001 polls)");
        assert!(!lines.iter().any(|l| l.contains("FrameGen0 stopped after")), "{lines:?}");
    }
}

/// FrameGen0 itself decides, not the sequence complete: with no
/// SeqComplete0 the down still completes, by `FGENSTS` 0; and with
/// `FGENSTS` stuck at 1 the counter that stood over the second window
/// decides (the LDB then goes down).
#[test]
fn the_stop_is_judged_by_fgensts_or_a_still_counter_not_the_sequence_complete() {
    let (res, lines, r) = down_lines(None, false, StopsOn::Disable, false);
    res.unwrap();
    assert!(lines.contains(&"verdin-imx95 LVDS down: SeqComplete0 not seen".to_string()), "{lines:?}");
    assert!(lines.contains(&"verdin-imx95 X12: FrameGen0 stopped after 0 us (1 polls): FGENSTS 0".to_string()));
    assert!(!r.sm.sm.borrow().on(13) && !r.sm.sm.borrow().enabled(38));

    let mut r = rig();
    r.m.display.faults.ensts_stuck = true;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
    r.log.borrow_mut().clear();
    let _ = display_down(&mut r.sm, &r.m, &r.env, &cfg, &up.stream);
    let log = r.log.borrow();
    // two windows waited (100 ms in poll steps) before the LDB's first write
    let first_ldb = log.iter().position(|e| matches!(*e, Ev::W(a, _) if (dm::LDB..dm::LDB + 0x1_0000).contains(&a)));
    let first_ldb = first_ldb.expect("the LDB goes down");
    let fg_off = log.iter().position(|e| *e == Ev::W(FGENABLE, 0)).unwrap();
    let waited: u32 = log[fg_off..first_ldb]
        .iter()
        .filter_map(|e| match e {
            Ev::Wait(us) => Some(*us),
            _ => None,
        })
        .sum();
    assert_eq!(waited, 2 * lv::FRAME_CHECK_US);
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
/// status words (+0x201C, +0x2020, +0x2B0008), one line each. Here nothing
/// stops FrameGen0 (the model's frames are its reads, so the counter moved
/// over the 1 s); `FGSTCTRL` reads with `Force_Disable` set by the stop.
#[test]
fn a_stop_timeout_logs_the_frame_counter_the_timestamps_and_the_irq_status() {
    let mut r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = None;
    r.m.display.stops_on = StopsOn::Never;
    // words the three extra reads must show (read when the wait ends)
    r.m.write32(dm::DPU + 0x201c, 0x1111_0001);
    r.m.write32(dm::DPU + 0x2020, 0x2222_8002);
    r.m.write32(dm::DPU + 0x2b_0008, 0x3333_0003);
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::FgRunning { wait, .. } = e else { panic!("{e:?}") };
    assert_eq!(
        (wait.reads.display_static, wait.reads.extdst0_static, wait.reads.fgstctrl),
        (0x1111_0001, 0x2222_8002, 0x7333_0003)
    );
    let (f, ts) = (wait.frame_start(), wait.ts_start);
    let (g, te) = (wait.frame_end(), wait.ts_end);
    let n = wait.frames();
    assert!(n > 0 && g == f + n, "{wait:?}");
    let l = failure_lines(&r.env, "FrameGen0 still running");
    assert_eq!(
        l,
        vec![
            "verdin-imx95 X12: FrameGen0 still running after 1000000 us (10001 polls)".to_string(),
            "verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1".to_string(),
            format!("verdin-imx95 X12: DISPIRQ0 INTERRUPTSTATUS0 {:#010x}", wait.irq),
            format!("verdin-imx95 X12: frame counter {f} -> {g} ({n} frames)"),
            "verdin-imx95 X12: moving: FrameGen0 still runs frames".to_string(),
            format!("verdin-imx95 X12: FGTIMESTAMP start 0x{ts:08x} (frame {f} line 0)"),
            format!("verdin-imx95 X12: FGTIMESTAMP end 0x{te:08x} (frame {g} line 0)"),
            "verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x11110001".to_string(),
            "verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC 0x22228002".to_string(),
            "verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x73330003".to_string(),
        ]
    );
}

/// A FrameGen0 that keeps running after the disable: the counter moved
/// over the 1 s, and the line says so.
#[test]
fn a_stop_timeout_with_a_running_frame_gen_says_moving() {
    let mut r = rig();
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = None;
    r.m.display.faults.fg_stuck = true;
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::FgRunning { wait, fg } = e else { panic!("{e:?}") };
    assert!(!wait.frozen() && wait.frames() > 0, "{wait:?}");
    assert_eq!(fg.fgensts, 1);
    let l = failure_lines(&r.env, "FrameGen0 still running");
    assert_eq!(l[1], "verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1", "{l:?}");
    assert_eq!(l[4], "verdin-imx95 X12: moving: FrameGen0 still runs frames", "{l:?}");
    assert!(l[5].starts_with(&format!("verdin-imx95 X12: FGTIMESTAMP start 0x{:08x} ", wait.ts_start)), "{l:?}");
    assert!(l[6].starts_with(&format!("verdin-imx95 X12: FGTIMESTAMP end 0x{:08x} ", wait.ts_end)), "{l:?}");
    assert!(l[7].starts_with("verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x"), "{l:?}");
    assert!(l[8].starts_with("verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC 0x"), "{l:?}");
    assert!(l[9].starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x"), "{l:?}");
}

/// The NotStopped path (the down's wait judged the still counter, FGENSTS
/// stayed 1, `display::stop`'s FGENSTS wait timed out) prints the same
/// report for that wait.
#[test]
fn a_frame_gen_still_running_logs_the_same_report() {
    let mut r = rig();
    r.m.display.faults.ensts_stuck = true;
    let mut sm = r.sm;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
    let Error::Display(display::Error::NotStopped(fg)) = e else { panic!("{e:?}") };
    let w = fg.stop.unwrap();
    let l = failure_lines(&r.env, "FrameGen0 still running");
    assert_eq!(l[0], "verdin-imx95 X12: FrameGen0 still running after 1000000 us (10001 polls)", "{l:?}");
    assert_eq!(l[1], "verdin-imx95 X12: FGENABLE 0 FGENSTS 0x1", "{l:?}");
    assert_eq!(
        l[3],
        format!("verdin-imx95 X12: frame counter {} -> {} ({} frames)", w.frame_start(), w.frame_end(), w.frames())
    );
    assert_eq!(l[4], "verdin-imx95 X12: frozen: FrameGen0 or its pixel clock stopped", "{l:?}");
    assert!(l[5].starts_with("verdin-imx95 X12: FGTIMESTAMP start 0x"), "{l:?}");
    assert!(l[6].starts_with("verdin-imx95 X12: FGTIMESTAMP end 0x"), "{l:?}");
    assert!(l[7].starts_with("verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC 0x"), "{l:?}");
    assert!(l[9].starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x"), "{l:?}");
}

/// No line of either failure is cut at the console's line length.
#[test]
fn no_failure_line_is_cut() {
    for (seq_after, stuck, ensts) in
        [(None, false, false), (None, true, false), (Some(1), true, false), (Some(1), false, true)]
    {
        let mut r = rig();
        let mut sm = r.sm;
        let cfg = Config::verdin(FB);
        r.m.display.faults.fg_stuck = stuck;
        r.m.display.faults.ensts_stuck = ensts;
        r.m.display.stops_on = StopsOn::Never;
        let up = display_up(&mut sm, &r.m, &r.env, &cfg).unwrap();
        r.m.display.seq_after = seq_after;
        display_down(&mut sm, &r.m, &r.env, &cfg, &up.stream).unwrap_err();
        for l in r.env.lines.borrow().iter() {
            assert!(l.len() <= crate::env::LINE_MAX && !l.ends_with("..."), "{} bytes: {l}", l.len());
        }
    }
}

/// One down after an up, its result and the lines it printed: the
/// sequence completing or not, FrameGen0 stuck or not, what stops it
/// (`stops`), DISPIRQ0 locked before the down or as the reset leaves it.
fn down_lines(
    seq_after: Option<u32>,
    stuck: bool,
    stops: StopsOn,
    locked: bool,
) -> (Result<(), Error>, Vec<String>, Rig) {
    let mut r = rig();
    let cfg = Config::verdin(FB);
    r.m.display.faults.fg_stuck = stuck;
    let up = display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
    r.m.display.seq_after = seq_after;
    r.m.display.stops_on = stops;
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
            for stops in STOPS {
                let (_, lines, _) = down_lines(seq_after, stuck, stops, locked);
                assert!(lines.len() >= 8, "{lines:?}");
                for l in &lines {
                    assert!(l.len() < lv::DIAG_LINE_MAX, "{} characters: {l}", l.len());
                    seen += 1;
                }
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
    // the read-back after the disable, all ones and all zeroes (its two
    // error lines)
    lv::log_disable_reads(&r.env, &dpu::DisableReads { fgenable: u32::MAX, fgensts: u32::MAX, fgstctrl: u32::MAX });
    lv::log_disable_reads(&r.env, &dpu::DisableReads { fgenable: 1, fgensts: 0, fgstctrl: 0 });
    lines.extend(r.env.lines.borrow().iter().cloned());
    assert!(lines.len() >= 20 + 12 + 5);
    for l in &lines {
        assert!(l.len() < lv::DIAG_LINE_MAX, "{} characters: {l}", l.len());
    }
}

/// The `StopWait` of a down that timed out, for a test to overwrite.
fn timed_out() -> dpu::StopWait {
    match down_lines(None, false, StopsOn::Never, false).0 {
        Err(Error::FgRunning { wait, .. }) => wait,
        e => panic!("{e:?}"),
    }
}

/// DISPIRQ0 unlocked (the reset state): LOCKSTATUS is read before the
/// block is written, never LOCKUNLOCK; the enable reads back; the down
/// says "unlocked" and completes, with no line about a lock.
#[test]
fn an_unlocked_dispirq0_is_read_reported_and_the_down_completes() {
    let (res, lines, r) = down_lines(Some(1), false, StopsOn::Disable, false);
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
    let (res, lines, r) = down_lines(Some(1), false, StopsOn::Disable, true);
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
    let stop = lines.iter().position(|l| l.contains("FGSTCTRL Force_Disable, FGENABLE 0")).unwrap();
    assert!(i < stop, "{lines:?}");
}

/// Locked, no sequence complete and nothing stops FrameGen0: the
/// timeout's report ends with the lock and the enable word again, as
/// errors, after the wait's lines (the last of them is the FGSTCTRL word).
#[test]
fn a_timeout_with_a_locked_dispirq0_repeats_the_lock_in_its_report() {
    let (res, lines, _) = down_lines(None, false, StopsOn::Never, true);
    assert!(matches!(res, Err(Error::FgRunning { .. })), "{res:?}");
    let end = lines.iter().position(|l| l.starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x")).unwrap();
    assert_eq!(
        lines[end + 1..],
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
    let (_, lines, _) = down_lines(None, false, StopsOn::Never, false);
    let end = lines.iter().position(|l| l.starts_with("verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL 0x")).unwrap();
    assert_eq!(
        lines[end + 1..],
        [
            "verdin-imx95 X12: DISPIRQ0 LOCKSTATUS 0x0: unlocked",
            "verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)",
        ]
    );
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

/// The success line names the time waited, the polls and what decided
/// (`FGENSTS 0` or `counter still`), then the frame counter values.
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
    assert!(lines[i].contains(" us (") && lines[i].ends_with(" polls): FGENSTS 0"), "{}", lines[i]);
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
/// moves, no sequence complete in 1 s: the down returns `FgRunning`
/// (-ETIMEDOUT at the C entry) and says the counter did not stop.
#[test]
fn the_old_sequence_without_the_display_master_times_out_with_a_moving_counter() {
    let mut r = rig();
    let cfg = Config::verdin(FB);
    let stream = old_up(&mut r, &cfg);
    assert_eq!(r.m.display.peek("dpu", EXTDST0_STATIC), 0);
    r.env.lines.borrow_mut().clear();
    let e = display_down(&mut r.sm, &r.m, &r.env, &cfg, &stream).unwrap_err();
    let Error::FgRunning { wait, fg } = e else { panic!("{e:?}") };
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
    let not_stopped = "verdin-imx95 LVDS down: FrameGen0 not stopped: the LDB and the power stay on";
    assert!(lines.contains(&not_stopped.to_string()), "{lines:?}");
    assert_eq!(lines.last().unwrap(), "verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 0x00100000 (wrote 0x00100000)");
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
    let stop = lines.iter().position(|l| l.contains("FGSTCTRL Force_Disable, FGENABLE 0")).unwrap();
    assert!(before < stop, "{lines:?}");
    assert!(lines.contains(&"verdin-imx95 LVDS down: SeqComplete0 seen".to_string()), "{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("not the display master") || l.contains("not stopped")), "{lines:?}");
    assert!(lines.iter().any(|l| l.starts_with("verdin-imx95 X12: FrameGen0 stopped after ")), "{lines:?}");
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

/// The disable in the display blocks' own log: the DomainMask lock and the
/// master bit read (ExtDst0 the master, written in the up's
/// `dpu::configure`), `FGSTCTRL` read and written back with
/// `Force_Disable` set (0x1 -> 0x40000001), `FGENABLE` = 0, then
/// `FGENABLE`, `FGENSTS` and `FGSTCTRL` read back at once, all before the
/// wait and long before the LDB's clocks are gated
/// (`LVDS_PHY_CLOCK_CONTROL` = 0x1E). Those two are FrameGen0's only
/// writes before the gate; no `FGSLR` token anywhere in the down.
#[test]
fn the_disable_is_force_disable_then_fgenable_0_read_back_before_the_ldb_gate() {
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
    let first_poll = dlog.iter().position(|x| matches!(x, Access::R("dpu", 0x2b_0098, _))).unwrap();
    let offs: Vec<(char, u32)> = dlog[fg_off - 5..fg_off + 4]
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
            ('R', FGSTCTRL_OFF),
            ('W', FGSTCTRL_OFF),
            ('W', FGENABLE_OFF),
            ('R', FGENABLE_OFF),
            ('R', FGENSTS_OFF),
            ('R', FGSTCTRL_OFF),
        ],
        "{dlog:?}"
    );
    assert!(matches!(dlog[fg_off - 4], Access::R(_, _, v) if v & 0x8000 != 0), "{dlog:?}");
    assert_eq!(dlog[fg_off - 1], Access::W("dpu", FGSTCTRL_OFF, FORCE_DISABLE | 1), "{dlog:?}");
    assert!(fg_off + 3 < first_poll && first_poll < gate, "{dlog:?}");
    // FrameGen0's two writes before the gate; no token anywhere
    let fg_writes: Vec<&Access> =
        dlog[..gate].iter().filter(|a| matches!(a, Access::W("dpu", 0x2b_0000..=0x2b_ffff, _))).collect();
    assert_eq!(
        fg_writes,
        [&Access::W("dpu", FGSTCTRL_OFF, FORCE_DISABLE | 1), &Access::W("dpu", FGENABLE_OFF, 0)],
        "{dlog:?}"
    );
    assert!(!dlog.iter().any(|a| matches!(a, Access::W("dpu", 0x2b_0090, _))), "{dlog:?}");
    // its line follows the stop's line, under DIAG_LINE_MAX
    let lines = r.env.lines.borrow();
    let i = lines.iter().position(|l| l == "verdin-imx95 LVDS down: FGSTCTRL Force_Disable, FGENABLE 0").unwrap();
    assert_eq!(lines[i + 1], "verdin-imx95 X12: after the disable FGENABLE 0 FGENSTS 0x0 FGSTCTRL 0x40000001");
    assert_eq!(lines[i - 2], "verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS 0x0: unlocked");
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

/// A disable that did not take (`FGENABLE` still 1, `Force_Disable` not
/// set) gets an error line each after the values.
#[test]
fn an_fgenable_that_reads_1_after_the_disable_is_an_error_line() {
    let r = rig();
    lv::log_disable_reads(&r.env, &dpu::DisableReads { fgenable: 1, fgensts: 1, fgstctrl: 1 });
    assert_eq!(
        *r.env.lines.borrow(),
        [
            "verdin-imx95 X12: after the disable FGENABLE 1 FGENSTS 0x1 FGSTCTRL 0x00000001",
            "verdin-imx95 X12: FGENABLE still reads 1: the disable write was not taken",
            "verdin-imx95 X12: FGSTCTRL Force_Disable reads 0: the write was not taken",
        ]
    );
}

/// Every hypothesis the model has for what stops FrameGen0 (module text of
/// `model_imx95_display`), the board's "nothing" last.
const STOPS: [StopsOn; 7] = [
    StopsOn::Disable,
    StopsOn::Token,
    StopsOn::ShdenOff,
    StopsOn::SyncTrigger,
    StopsOn::SeqTrigger,
    StopsOn::ForceDisable,
    StopsOn::Never,
];

/// The down writes `Force_Disable` and `FGENABLE` = 0 and nothing else of
/// the ladder's: it stops a FrameGen0 that takes a plain disable and one
/// that needs `Force_Disable` (the board, session 6); under every other
/// hypothesis FrameGen0 runs on and the down returns `FgRunning` with no
/// LDB register written after the stop (c1).
#[test]
fn the_down_stops_a_frame_gen_that_takes_force_disable_and_no_other_candidate() {
    for stops in STOPS {
        let (res, lines, r) = down_lines(Some(1), false, stops, false);
        let log = r.log.borrow();
        let fg_off = log.iter().position(|e| *e == Ev::W(FGENABLE, 0)).unwrap();
        let ldb = |e: &Ev| matches!(*e, Ev::W(a, _) if (dm::LDB..dm::LDB + 0x1_0000).contains(&a));
        let first_ldb = log[fg_off..].iter().position(ldb).map(|i| i + fg_off);
        // none of the ladder's other writes: no token, no ShdEn clear, no
        // ExtDst0 or DomainBlend0 trigger
        let dlog = r.m.display.log();
        let gate = dlog.iter().position(|a| *a == Access::W("ldb", 0x0, 0x1E)).unwrap_or(dlog.len());
        assert!(
            !dlog[..gate]
                .iter()
                .any(|a| matches!(a, Access::W("dpu", FGSLR_OFF | ED0_TRIGGER | DB0_CONTROLTRIGGER, _))),
            "{stops:?}: {dlog:?}"
        );
        assert!(!dlog.iter().any(|a| matches!(a, Access::W("dpu", FGSTCTRL_OFF, 0))), "{stops:?}");
        if matches!(stops, StopsOn::Disable | StopsOn::ForceDisable) {
            res.unwrap_or_else(|e| panic!("{stops:?}: {e:?} {lines:?}"));
            assert!(first_ldb.is_some(), "{stops:?}");
            assert!(lines.iter().any(|l| l.ends_with("polls): FGENSTS 0")), "{stops:?}: {lines:?}");
            assert!(!r.sm.sm.borrow().on(13) && !r.sm.sm.borrow().enabled(38), "{stops:?}");
        } else {
            assert!(matches!(res, Err(Error::FgRunning { .. })), "{stops:?}: {res:?}");
            assert_eq!(first_ldb, None, "{stops:?}");
            assert_eq!(r.m.display.peek("ldb", 0x0), 0x14, "{stops:?}");
            assert!(r.sm.sm.borrow().on(13), "{stops:?}");
        }
        assert!(r.m.display.refused().is_empty(), "{stops:?}: {:?}", r.m.display.refused());
    }
}

/// `PIXENGCFG` ExtDst0 trigger (DPU + 0x111014) and DomainBlend0
/// `CONTROLTRIGGER` (DPU + 0x2A000C), restated from `PERI_DISPLAY_SEERIS.h`.
const ED0_TRIGGER: u32 = 0x11_1014;
const DB0_CONTROLTRIGGER: u32 = 0x2a_000c;
const FGSLR_OFF: u32 = 0x2b_0090;

/// c1, as the board will run it (`Force_Disable` needed, the frame in
/// flight ends only while the pixel clock runs; and the same with
/// `FGENSTS` stuck, judged by the still counter): in the down's log the
/// `Force_Disable` write, `FGENABLE` = 0 and the read that judged FrameGen0
/// stopped all come before the `LVDS_PHY_CLOCK_CONTROL` 0x1E write and
/// before any other LDB write; and the success line is printed before the
/// LDB goes down.
#[test]
fn frame_gen_is_judged_stopped_before_any_ldb_write() {
    for ensts_stuck in [false, true] {
        let mut r = rig();
        r.m.display.stops_on = StopsOn::ForceDisable;
        r.m.display.faults.frame_end_needed = true;
        r.m.display.faults.ensts_stuck = ensts_stuck;
        let cfg = Config::verdin(FB);
        let up = display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
        r.m.display.clear_log();
        r.env.lines.borrow_mut().clear();
        let res = display_down(&mut r.sm, &r.m, &r.env, &cfg, &up.stream);
        // FGENSTS stuck: display::stop's second wait fails after the LDB
        assert_eq!(res.is_ok(), !ensts_stuck, "{res:?}");
        let dlog = r.m.display.log();
        let at = |a: Access| dlog.iter().position(|x| *x == a).unwrap_or_else(|| panic!("{a:?} not in {dlog:?}"));
        let force = at(Access::W("dpu", FGSTCTRL_OFF, FORCE_DISABLE | 1));
        let fg_off = at(Access::W("dpu", FGENABLE_OFF, 0));
        let first_ldb = dlog.iter().position(|a| matches!(a, Access::W("ldb", ..))).unwrap();
        let gate = at(Access::W("ldb", 0x0, 0x1E));
        // the judging read: FGENSTS 0, or the counter's last read before
        // the LDB (the second window's end)
        let judged = if ensts_stuck {
            dlog[..first_ldb].iter().rposition(|a| matches!(a, Access::R("dpu", 0x2b_0098, _))).unwrap()
        } else {
            fg_off + dlog[fg_off..].iter().position(|a| *a == Access::R("dpu", FGENSTS_OFF, 0)).unwrap()
        };
        assert!(force < fg_off && fg_off < judged && judged < first_ldb && first_ldb <= gate, "{dlog:?}");
        let lines = r.env.lines.borrow();
        let ok = lines.iter().position(|l| l.starts_with("verdin-imx95 X12: FrameGen0 stopped after ")).unwrap();
        let want = if ensts_stuck { "counter still" } else { "FGENSTS 0" };
        assert!(lines[ok].ends_with(want), "{lines:?}");
    }
}

/// Up, down, up, down on one board: the second up's `dpu::configure`
/// clears `Force_Disable` (`FGSTCTRL` 0x40000001 -> 0x1) before
/// `FGENABLE` = 1, FrameGen0 runs in sync again (`FGENABLE` 1, the up
/// returns), and the second down stops it the same way. The model holds a
/// start under the bit, and needs it to stop (`StopsOn::ForceDisable`).
#[test]
fn an_up_after_a_down_clears_force_disable_and_frame_gen_runs_again() {
    let mut r = rig();
    r.m.display.stops_on = StopsOn::ForceDisable;
    r.m.display.faults.frame_end_needed = true;
    let cfg = Config::verdin(FB);
    let up = display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
    display_down(&mut r.sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    assert_eq!(r.m.display.peek("dpu", FGSTCTRL_OFF), FORCE_DISABLE | 1);
    assert_eq!(r.m.display.peek("dpu", FGENABLE_OFF), 0);
    r.log.borrow_mut().clear();
    let up = display_up(&mut r.sm, &r.m, &r.env, &cfg).unwrap();
    let cleared = pos(&r.log, &Ev::W(FGSTCTRL, 1));
    let start = pos(&r.log, &Ev::W(FGENABLE, 1));
    assert!(cleared < start);
    assert_eq!(r.m.display.peek("dpu", FGSTCTRL_OFF) & FORCE_DISABLE, 0);
    assert_eq!(r.m.display.peek("dpu", FGENABLE_OFF), 1);
    assert!(dpu::fg_status(&r.m, dm::DPU).in_sync());
    assert_eq!(r.m.display.scanned(), Some(FB.addr));
    display_down(&mut r.sm, &r.m, &r.env, &cfg, &up.stream).unwrap();
    assert_eq!(r.m.display.peek("dpu", FGSTCTRL_OFF), FORCE_DISABLE | 1);
    assert!(!r.sm.sm.borrow().on(13) && !r.sm.sm.borrow().enabled(38));
    assert!(r.m.display.refused().is_empty(), "{:?}", r.m.display.refused());
}
