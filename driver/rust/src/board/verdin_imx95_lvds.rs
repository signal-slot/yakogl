// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The Verdin iMX95 on the Mallow, the whole picture on X12: the Toradex
//! Capacitive Touch Display 10.1" LVDS on the Mallow's native LVDS
//! connector (the owner's board since 2026-11-24), cold, in the order of
//! driver/docs/imx95-display.md section 4(b'):
//!
//! | note step | what | here |
//! |---|---|---|
//! | 1, 2, 4, 5 (configured) | DISPLAY on, LDBPLL_VCO 2,986.2 MHz and LDBPLL 497.7 MHz over SCMI; display CSR engine clock = LDB PLL / 7, interleaver bypass; interleaver channel 0; the DPU's one plane, not started; pixel link 0 (as Linux has it, U5) | `display::prepare` with [`Route::Lvds`] |
//! | 3 | the LDB: clock gates, pixel mapper (channel 0 from DI0, 24-bit SPWG), LVDS PHY 0 | `soc::imx95::ldb::up` |
//! | 5 (started) | FrameGen0 on, wait for `PrimSyncStat` | `display::start` |
//! | 6 | the backlight: TPM5's clock over SCMI, TPM5 channel 0 low-true at 119/255 of 150 Hz, then GPIO5_IO04 high | [`backlight_on`] |
//!
//! No bridge, no I2C, no CAMERA domain, no DSI host: the X12 path is the
//! DPU's stream on the SoC's own LVDS pins (Verdin pins 88-114, `LVDS_1_A`
//! on the Mallow's X12, `MAL:` Tables 16-17).
//!
//! The board's facts, from the devicetrees (Toradex's
//! `imx95-verdin-panel-cap-touch-10inch-lvds.dtso`, the Verdin module's
//! `imx95-verdin.dtsi`), hal_nxp's `fsl_iomuxc.h` for the i.MX 95 and the
//! board's Linux (2026-11-25):
//! - the panel: 1280x800 at 71.1 MHz, its timing as Linux's FrameGen0 holds
//!   it ([`PANEL`], `display::VERDIN_LVDS_10INCH`);
//! - the backlight PWM: Verdin `PWM_2` (SODIMM 16, Mallow X12 pin 35) is the
//!   pad GPIO_IO06, whose mux 1 is TPM5 channel 0
//!   (`IOMUXC_PAD_GPIO_IO06__TPM5_CH0`); TPM5 is 0x42500000
//!   (`nxp_mimx95_a55.dtsi` `tpm5`); Linux's pwm shows
//!   `platform/42500000.pwm` channel 0 "backlight-lvds-native", period
//!   6,666,667 ns, duty 3,111,111 ns, polarity inverse, brightness 4 of 7:
//!   [`BACKLIGHT`] (119 of 255 low-true, the duty Linux runs);
//! - the backlight enable: Verdin `I2S_2_D_OUT` (SODIMM 46, X12 pin 37) is
//!   the pad XSPI1_DATA4, mux 5 GPIO5_IO04
//!   (`IOMUXC_PAD_XSPI1_DATA4__GPIO5_IO_BIT4`); GPIO5 is the RGPIO at
//!   0x43850000 ([`GPIO5_BASE`], [`EN_PIN`] 4), active high;
//! - the TPM5 clock is SCMI clock 154 (`IMX95_CLK_TPM5`, 41 + 113).
//!
//! The pads' mux is the board devicetree's (pinctrl through the System
//! Manager, the C side applies it before [`display_up`]).
//!
//! The RGPIO's registers are hal_nxp's BSD-3 `PERI_RGPIO.h` (:425-430: PDOR
//! 0x40, PSOR 0x44, PCOR 0x48, PDDR 0x54; the generator does not parse that
//! header's byte array, so the four offsets are written here); the order is
//! `fsl_rgpio.c` `RGPIO_PinInit` for an output: the level first, then the
//! direction.

use crate::env::Env;
use crate::firmware::scmi::{self, Transport};
use crate::ip::tpm_pwm::{self, Pwm};
use crate::mmio::Mmio;
use crate::soc::imx95::display::{self, Stream0, StreamConfig};
use crate::soc::imx95::display_power;
use crate::soc::imx95::dpu::{self, Form, Framebuffer, Route};
use crate::soc::imx95::ldb;
use crate::soc::imx95::regs::display_seeris as r;
use crate::soc::imx95::sm::{self, Fault};
use crate::video::VideoMode;
use crate::ylog;

/// The Toradex 10.1" LVDS panel as Linux runs it.
pub const PANEL: VideoMode = display::VERDIN_LVDS_10INCH;

/// TPM5 (`nxp_mimx95_a55.dtsi` `tpm5: tpm@42500000`).
pub const TPM5_BASE: usize = 0x4250_0000;
/// `IMX95_CLK_TPM5` (imx95_clock.h:166, 41 + 113).
pub const CLK_TPM5: u32 = 154;
/// GPIO5 (`nxp_mimx95_a55.dtsi` `gpio5: gpio@43850000`, `nxp,imx-rgpio`).
pub const GPIO5_BASE: usize = 0x4385_0000;
/// The backlight enable: GPIO5_IO04.
pub const EN_PIN: u32 = 4;

/// RGPIO registers (`PERI_RGPIO.h`).
pub mod rgpio {
    pub const PDOR: u32 = 0x40;
    pub const PSOR: u32 = 0x44;
    pub const PCOR: u32 = 0x48;
    pub const PDDR: u32 = 0x54;
}

/// FrameGen0's sequence complete: display stream 0's `DisEngCfg` "sequence
/// complete 0", bit 20 of an interrupt block's group 0 words (NXP's
/// `dpu95.h` `DPU95_IRQ_DISENGCFG_SEQCOMPLETE0` = 20; hal_nxp's BSD-3
/// `drivers/dpu_1/fsl_dpu.h` `kDPU_Group0DiSengcfgSeqComplete0Interrupt` =
/// `1U << 20U`). It sets when FrameGen0 has finished the frame it was
/// running after `FGENABLE` is cleared: the disable is done and the pixel
/// clock may go. The FrameGen0 status word `FGENSTS` itself has only
/// `EnSts` (bit 0) and `PanicStat` (bit 1).
///
/// Linux takes this event from the display engine 0 interrupt block
/// ([`DISP_IRQ0`]), not from the common-control block at DPU + 0x1000
/// (`IRQ_INTERRUPTSTATUS0`, the one `dpu::wait_flip` polls): NXP's
/// `dpu95-core.c` maps `comctrl_irq_reg` at `dpu_base + 0x1000` for the
/// software interrupts only and `disp_irq0_reg` at `dpu_base + 0x381000`
/// for `DPU95_IRQ_DISENGCFG_SEQCOMPLETE0` (`dpu95_dec_seqcomplete0_irq_handler`
/// -> `dpu95_disp_irq0_handle`). The board check after 211ed16a polled the
/// common-control word for 1 s and never saw the bit.
pub const SEQ_COMPLETE0: u32 = 1 << 20;
/// How long [`display_down`]'s step 0 waits for [`SEQ_COMPLETE0`], polled
/// every `dpu::POLL_STEP_US`: 200 ms, twelve frames of the panel's 60 Hz
/// where the frame `FGENABLE` = 0 ends takes at most one (16.7 ms). Linux
/// waits up to 1 s (`HZ`, `DPU95_CRTC_WAIT_FOR_COMPLETION_TIMEOUT`); that
/// second is now the whole ladder's ([`STOP_LADDER_BUDGET_US`]). The board
/// waited the full 1 s at f3c96af4 and saw 60 frames go by.
pub const SEQ_COMPLETE_BUDGET_US: u32 = 200_000;
/// The whole stop ladder's budget: step 0's wait, every step's
/// [`FRAME_CHECK_US`] window and the one second window of the step whose
/// `FGENSTS` read 0 ([`stop_ladder`]) together stay within Linux's 1 s.
pub const STOP_LADDER_BUDGET_US: u32 = 1_000_000;
const _: () = assert!(
    SEQ_COMPLETE_BUDGET_US + (dpu::StopStep::LADDER.len() as u32 + 1) * FRAME_CHECK_US <= STOP_LADDER_BUDGET_US
);

/// `DOMAINMASK_EXTDST0_STATIC.is_display_master` (bit 15), with its
/// sources at [`dpu::EXTDST_MASTER`]. Ours never set it before b1b0bab3:
/// the board read 0x0 at DPU + 0x2020 (vi95-down-board-check3), and after
/// `FGENABLE` = 0 FrameGen0 ran on at 60 frames a second with no sequence
/// complete (vi95-down-latch-study, and again at de7ba37b, record
/// 20261130-1920-triangle-de7ba37b). `dpu::configure` writes it, with
/// `DOMAINMASK_SEERIS_DISPLAY_STATIC` = 0, in [`display::prepare`]
/// (vi95-fgdisable-study); [`display_up`] and [`display_down`] read it back
/// ([`log_master`]).
pub const EXTDST_MASTER: u32 = dpu::EXTDST_MASTER;
/// How long [`display_down`] watches the frame counter after each step of
/// its stop ladder (three frames at 60 Hz): [`dpu::watch_frames`],
/// [`log_stop_step`].
pub const FRAME_CHECK_US: u32 = 50_000;

/// The display engine 0 interrupt block and its group 0 words
/// ([`dpu::DISP_IRQ0`], [`dpu::disp_irq`], with their sources).
pub use crate::soc::imx95::dpu::{disp_irq, DISP_IRQ0};

/// The backlight as Linux runs it (module text): TPM5 channel 0, 150 Hz,
/// low-true, 119 of 255.
pub const BACKLIGHT: Pwm = Pwm { channel: 0, period_ns: 6_666_667, level: 119, max: 255, low_true: true };

/// The protection words of the display engine 0 interrupt block, from the
/// block's base ([`DISP_IRQ0`]): hal_nxp's BSD-3 `PERI_DISPLAY_SEERIS.h`
/// `DISPIRQ0_LOCKUNLOCK` (write-only, offset 0x381000) and
/// `DISPIRQ0_LOCKSTATUS` (read-only, offset 0x381004), with the status
/// bits `LockStatus` (0), `PrivilegeStatus` (4) and `FreezeStatus` (8).
/// The block has an unlock counter, 1 after reset; a key written to
/// `LOCKUNLOCK` moves it and "when the counter value is null, lock
/// protection is active" (the header's text).
///
/// Linux never touches either word: NXP's `dpu95-core.c` reads and writes
/// this block only through `dpu95_disp_irq0_read`/`dpu95_disp_irq0_write`
/// with `INTERRUPTENABLE(n)`, `INTERRUPTCLEAR(n)` and `INTERRUPTSTATUS(n)`
/// (`dpu95_irq_hw_init`, `dpu95_disp_irq0_handle`, the generic irq chip's
/// `regs.ack`/`regs.mask`), and upstream `dc-ic.c`'s regmap tables for the
/// i.MX 8QXP block start at 0x8. So [`display_down`] does not write a key
/// either: it reads the status before its wait and, when the block reads
/// locked, says so and that its own `INTERRUPTCLEAR0`/`INTERRUPTENABLE0`
/// writes are then not taken ([`log_disp_irq0_lock`]). The keys are named
/// for the host model and for whoever decides to unlock.
pub mod disp_irq_lock {
    pub const LOCKUNLOCK: u32 = 0x00;
    pub const LOCKSTATUS: u32 = 0x04;
    /// `LOCKSTATUS.LockStatus`: lock protection is active.
    pub const LOCKED: u32 = 1 << 0;
    /// `LOCKSTATUS.PrivilegeStatus`: privilege protection is enabled.
    pub const PRIVILEGE: u32 = 1 << 4;
    /// `LOCKSTATUS.FreezeStatus`: keys have no effect until reset.
    pub const FROZEN: u32 = 1 << 8;
    /// `LOCKUNLOCK` key: decrements the unlock counter (0: locked).
    pub const KEY_LOCK: u32 = 0x5651_F763;
    /// `LOCKUNLOCK` key: increments the unlock counter (at most 15).
    pub const KEY_UNLOCK: u32 = 0x691D_B936;
    /// `LOCKUNLOCK` key: freezes the protection status until reset.
    pub const KEY_FREEZE: u32 = 0xFBE8_B1E6;
}

/// No line [`display_down`] prints is this long: the board's console cut
/// the longer ones (the down after the FrameGen stop fix lost part of its
/// timeout report), so each line carries one value group.
pub const DIAG_LINE_MAX: usize = 100;

/// `DISPIRQ0_LOCKSTATUS` and what [`display_down`] read back from
/// `DISPIRQ0_INTERRUPTENABLE0` after it enabled [`SEQ_COMPLETE0`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrqLock {
    pub lockstatus: u32,
    pub enable: u32,
}

impl IrqLock {
    pub const fn locked(&self) -> bool {
        self.lockstatus & disp_irq_lock::LOCKED != 0
    }
    pub const fn frozen(&self) -> bool {
        self.lockstatus & disp_irq_lock::FROZEN != 0
    }
    /// The enable write was taken: the bit reads back.
    pub const fn enable_taken(&self) -> bool {
        self.enable & SEQ_COMPLETE0 != 0
    }
    pub const fn state(&self) -> &'static str {
        match (self.locked(), self.frozen()) {
            (false, false) => "unlocked",
            (false, true) => "unlocked, frozen",
            (true, false) => "locked",
            (true, true) => "locked, frozen",
        }
    }
}

/// The DISPIRQ0 lock on the console, one value group per line: the status
/// word, the enable word read back, and for a locked block (or an enable
/// that did not read back) what that means for the wait. `lvl_err` prints
/// the two value lines as errors (the timeout's report).
pub fn log_disp_irq0_lock(env: &impl Env, l: &IrqLock, lvl_err: bool) {
    let lvl = if lvl_err { crate::env::Level::Err } else { crate::env::Level::Inf };
    env.log(lvl, format_args!("verdin-imx95 X12: DISPIRQ0 LOCKSTATUS {:#x}: {}", l.lockstatus, l.state()));
    env.log(
        lvl,
        format_args!("verdin-imx95 X12: DISPIRQ0 INTERRUPTENABLE0 {:#010x} (wrote {:#010x})", l.enable, SEQ_COMPLETE0),
    );
    if l.locked() {
        ylog!(env, Err, "verdin-imx95 X12: DISPIRQ0 is locked: Linux never unlocks it, nor do we");
        ylog!(env, Err, "verdin-imx95 X12: locked: INTERRUPTCLEAR0/ENABLE0 writes are not taken");
        ylog!(env, Err, "verdin-imx95 X12: locked: a SeqComplete0 seen may be stale, or never show");
    } else if !l.enable_taken() {
        ylog!(env, Err, "verdin-imx95 X12: DISPIRQ0 reads unlocked, yet ENABLE0 did not take bit 20");
    }
}

/// The whole X12 picture's configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub display: display::Bases,
    pub stream: StreamConfig,
    pub ldb: usize,
    pub ldb_form: ldb::Form,
    pub tpm: usize,
    pub gpio: usize,
    pub backlight: Pwm,
}

impl Config {
    /// The 10.1" LVDS panel showing `fb`: the defaults the design note's
    /// section 4(b') names (pixel link on as Linux has it, `fsl_dpu.c`'s DPU
    /// words, the dump's LDB words).
    pub const fn verdin(fb: Framebuffer) -> Config {
        Config {
            display: display::Bases::PHYS,
            stream: StreamConfig {
                mode: PANEL,
                route: Route::Lvds { pixel_link: true },
                fb,
                power: display_power::Config::VERDIN_LVDS_10INCH,
                form: Form::Hal,
            },
            ldb: ldb::LDB_BASE,
            ldb_form: ldb::Form::Linux,
            tpm: TPM5_BASE,
            gpio: GPIO5_BASE,
            backlight: BACKLIGHT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The DPU side: power and LDB PLL, routing, DPU, FrameGen0's sync.
    Display(display::Error),
    /// The down: no step of the stop ladder ([`stop_ladder`]) froze
    /// FrameGen0's frame counter. `wait` is step 0's wait for
    /// [`SEQ_COMPLETE0`] (up to [`SEQ_COMPLETE_BUDGET_US`] after `FGENABLE`
    /// was cleared): the time, the polls, `FGTIMESTAMP` after the disable and
    /// at the end (the frame counter), the last [`DISP_IRQ0`]
    /// `INTERRUPTSTATUS0`; `comctrl` the common-control block's
    /// `IRQ_INTERRUPTSTATUS0` after the ladder (for the record), `fg`
    /// FrameGen0's state then. No LDB register was written; the LDB's clocks
    /// and the display's power were left on.
    SeqTimeout { wait: dpu::StopWait, comctrl: u32, fg: dpu::FgStatus },
    /// TPM5's clock over SCMI: the message (CLOCK_CONFIG_SET 0x07 or
    /// CLOCK_RATE_GET 0x06) and what came back; the picture is up, dark.
    BacklightClock { msg: u8, fault: Fault },
    /// TPM5 reads 0 Hz; the picture is up, dark.
    BacklightRate,
    /// The PWM (errno); the picture is up, dark.
    Backlight(i32),
}

/// What [`display_up`] brought up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Up {
    pub stream: Stream0,
    /// The LVDS CSR's four words as they read after the start.
    pub ldb: [u32; 4],
    /// TPM5's clock as the SM reports it.
    pub tpm_hz: u64,
    pub backlight: tpm_pwm::Plan,
}

fn clock<T: Transport>(t: &mut T, msg: u8, words: &[u32], want: usize) -> Result<sm::Resp, Error> {
    sm::call(t, scmi::PROTO_CLOCK, msg, words, want).map_err(|fault| Error::BacklightClock { msg, fault })
}

/// Drive the RGPIO pin: the level, then the direction (output).
pub fn enable_pin(m: &impl Mmio, gpio: usize, high: bool) {
    let bit = 1 << EN_PIN;
    let reg = if high { rgpio::PSOR } else { rgpio::PCOR };
    m.write32(gpio + reg as usize, bit);
    let a = gpio + rgpio::PDDR as usize;
    m.write32(a, m.read32(a) | bit);
}

/// The backlight on (Linux's pwm-backlight order: the PWM, then the
/// enable): TPM5's clock enabled and read over SCMI, the PWM started, then
/// GPIO5_IO04 high.
pub fn backlight_on<T: Transport>(t: &mut T, m: &impl Mmio, cfg: &Config) -> Result<(u64, tpm_pwm::Plan), Error> {
    clock(t, scmi::CLOCK_CONFIG_SET, &[CLK_TPM5, scmi::CLOCK_ENABLE, 0], 0)?;
    let r = clock(t, scmi::CLOCK_RATE_GET, &[CLK_TPM5], 2)?;
    let hz = r.get(0) as u64 | (r.get(1) as u64) << 32;
    if hz == 0 {
        return Err(Error::BacklightRate);
    }
    let plan = tpm_pwm::start(m, cfg.tpm, &cfg.backlight, hz).map_err(Error::Backlight)?;
    enable_pin(m, cfg.gpio, true);
    Ok((hz, plan))
}

/// The backlight off: the enable low, the PWM stopped, TPM5's clock off.
pub fn backlight_off<T: Transport>(t: &mut T, m: &impl Mmio, cfg: &Config) -> Result<(), Error> {
    enable_pin(m, cfg.gpio, false);
    tpm_pwm::stop(m, cfg.tpm);
    clock(t, scmi::CLOCK_CONFIG_SET, &[CLK_TPM5, scmi::CLOCK_DISABLE, 0], 0).map(|_| ())
}

/// The picture on the 10.1" LVDS panel (the module documentation's order).
/// On an error what was already switched on stays on; [`display_down`]
/// takes it down.
pub fn display_up<T: Transport>(t: &mut T, m: &impl Mmio, env: &impl Env, cfg: &Config) -> Result<Up, Error> {
    let mut delay = |us: u32| env.busy_wait_us(us);
    let prepared = display::prepare(t, m, &cfg.display, &cfg.stream, &mut delay).map_err(Error::Display)?;
    // ExtDst0 the display master: dpu::configure wrote it in the prepare,
    // before the pixel clock arrives and FrameGen0 starts ([`EXTDST_MASTER`])
    log_master(env, m, cfg.display.dpu, "after the write");
    let words = ldb::words(&prepared.mode, cfg.ldb_form);
    ldb::up(m, cfg.ldb, &words, &mut delay);
    let stream = display::start(m, &cfg.display, &prepared, &mut delay).map_err(Error::Display)?;
    let (tpm_hz, backlight) = backlight_on(t, m, cfg)?;
    let ldb = ldb::read(m, cfg.ldb);
    let mode = &prepared.mode;
    ylog!(
        env,
        Inf,
        "verdin-imx95 LVDS: {}x{} at {} kHz (LDB PLL / 7), LDB {:#010x} {:#010x} {:#010x} {:#010x}, backlight {}/{} low-true",
        mode.hactive,
        mode.vactive,
        prepared.pix_hz / 1000,
        ldb[0],
        ldb[1],
        ldb[2],
        ldb[3],
        cfg.backlight.level,
        cfg.backlight.max
    );
    Ok(Up { stream, ldb, tpm_hz, backlight })
}

/// The DomainMask block's protection (`DOMAINMASK_MASKLOCKSTATUS`, DPU +
/// 0x2004) on one line, then `DOMAINMASK_EXTDST0_STATIC` and
/// `DOMAINMASK_SEERIS_DISPLAY_STATIC` read back on the next, `when` naming
/// the moment. A locked block gets an error line (the master write was not
/// taken), and so does a master bit that did not read back. Returns the
/// bit.
pub fn log_master(env: &impl Env, m: &impl Mmio, base: usize, when: &str) -> bool {
    let lockstatus = m.read32(base + dpu::DOMAINMASK_MASKLOCKSTATUS as usize);
    let lock = IrqLock { lockstatus, enable: 0 };
    ylog!(env, Inf, "verdin-imx95 X12: DOMAINMASK MASKLOCKSTATUS {:#x}: {}", lockstatus, lock.state());
    if lock.locked() {
        ylog!(env, Err, "verdin-imx95 X12: DOMAINMASK is locked: its writes (the master bit) are not taken");
    }
    let ext = m.read32(base + dpu::DOMAINMASK_EXTDST0_STATIC as usize);
    let disp = m.read32(base + dpu::DOMAINMASK_SEERIS_DISPLAY_STATIC as usize);
    ylog!(env, Inf, "verdin-imx95 X12: EXTDST0_STATIC {:#010x} DISPLAY_STATIC {:#010x} {}", ext, disp, when);
    let master = ext & EXTDST_MASTER != 0;
    if !master {
        ylog!(env, Err, "verdin-imx95 X12: ExtDst0 is not the display master: the disable will not latch");
    }
    master
}

/// One step of the stop ladder on one line under [`DIAG_LINE_MAX`]:
/// `X12: stop step <n> <name>: <writes>; EN e STS s ST 0x...; A->B
/// <frozen|ended|moving>`, with `FGENABLE`'s `FgEn`, `FGENSTS`'s `EnSts` and
/// `PanicStat`, `FGSTCTRL` read after the window, and the frame index at
/// the start and the end of the [`FRAME_CHECK_US`] window. `ended`: the
/// counter moved, but `FGENSTS.EnSts` reads 0 after the window (the frame
/// in flight finished, as step 5 on the board at d6a14ec3); [`stop_ladder`]
/// then watches a second window. Returns whether the counter stood
/// (frozen).
pub fn log_stop_step(env: &impl Env, step: dpu::StopStep, d: &dpu::DisableReads, frames: (u32, u32)) -> bool {
    let frozen = frames.0 == frames.1;
    let ended = !frozen && !ensts_running(d);
    let sts = r::diseng_framegen0_fgensts::ENSTS_MASK | r::diseng_framegen0_fgensts::PANICSTAT_MASK;
    let lvl = if frozen || ended { crate::env::Level::Inf } else { crate::env::Level::Err };
    env.log(
        lvl,
        format_args!(
            "X12: stop step {} {}: {}; EN {} STS {} ST {:#x}; {}->{} {}",
            step.index(),
            step.name(),
            step.writes(),
            d.fgenable & r::diseng_framegen0_fgenable::FGEN_MASK,
            d.fgensts & sts,
            d.fgstctrl,
            frames.0,
            frames.1,
            if frozen {
                "frozen"
            } else if ended {
                "ended"
            } else {
                "moving"
            }
        ),
    );
    frozen
}

/// `FGENSTS.EnSts` as read after a step's window: FrameGen0 still runs.
pub const fn ensts_running(d: &dpu::DisableReads) -> bool {
    d.fgensts & r::diseng_framegen0_fgensts::ENSTS_MASK != 0
}

/// The second window of a step whose counter moved while `FGENSTS` read 0
/// after it ([`stop_ladder`]), on one line under [`DIAG_LINE_MAX`]: `X12:
/// stop step <n> <name>: STS 0, again A->B <frozen|moving>`. Returns whether
/// the counter stood.
pub fn log_second_window(env: &impl Env, step: dpu::StopStep, frames: (u32, u32)) -> bool {
    let frozen = frames.0 == frames.1;
    let lvl = if frozen { crate::env::Level::Inf } else { crate::env::Level::Err };
    env.log(
        lvl,
        format_args!(
            "X12: stop step {} {}: STS 0, again {}->{} {}",
            step.index(),
            step.name(),
            frames.0,
            frames.1,
            if frozen { "frozen" } else { "moving" }
        ),
    );
    frozen
}

/// The stop ladder after step 0's wait (the module text of
/// [`display_down`]): step 0's frame watch, then each further
/// [`dpu::StopStep`] in [`dpu::StopStep::LADDER`] order until one stops
/// FrameGen0. A step stops it when the frame counter stands over its
/// [`FRAME_CHECK_US`] window, or when the counter moved but `FGENSTS.EnSts`
/// reads 0 after the window (the frame in flight finished) and the counter
/// then stands over a second window. Board session 6 (d6a14ec3) saw the
/// second kind: step 5 `force-disable` read `STS 0` after one more frame
/// (3650->3651), which the frozen test alone judged moving. Each step
/// prints its [`log_stop_step`] line, a second window its
/// [`log_second_window`] line. Returns the step that stopped it, or `None`
/// when every step left it running. Writes nothing outside the DPU.
pub fn stop_ladder(m: &impl Mmio, env: &impl Env, base: usize) -> Option<dpu::StopStep> {
    let mut delay = |us: u32| env.busy_wait_us(us);
    for step in dpu::StopStep::LADDER {
        // step 0's write (FGENABLE = 0) was done before its wait
        if step != dpu::StopStep::Linux {
            dpu::stop_step(m, base, step);
        }
        let frames = dpu::watch_frames(m, base, FRAME_CHECK_US, &mut delay);
        let reads = dpu::disable_reads(m, base);
        let stopped = log_stop_step(env, step, &reads, frames)
            || !ensts_running(&reads)
                && log_second_window(env, step, dpu::watch_frames(m, base, FRAME_CHECK_US, &mut delay));
        if stopped {
            ylog!(env, Inf, "X12: FrameGen0 stopped by step {} {}", step.index(), step.name());
            return Some(step);
        }
    }
    None
}

/// FrameGen0's words right after `FGENABLE` = 0 ([`dpu::disable_reads`]),
/// one line: `FGENABLE` 0 says the write was taken; `FGENSTS` 1 is
/// expected then (the running frame ends first); `FGSTCTRL` is the shadow
/// control (0x1, `ShdEn`, as `dpu::configure` leaves it).
pub fn log_disable_reads(env: &impl Env, d: &dpu::DisableReads) {
    ylog!(
        env,
        Inf,
        "verdin-imx95 X12: after the disable FGENABLE {} FGENSTS {:#x} FGSTCTRL {:#010x}",
        d.fgenable,
        d.fgensts,
        d.fgstctrl
    );
    if d.fgenable & r::diseng_framegen0_fgenable::FGEN_MASK != 0 {
        ylog!(env, Err, "verdin-imx95 X12: FGENABLE still reads 1: the disable write was not taken");
    }
}

/// One failed FrameGen0 wait on the console. Both failure paths of
/// [`display_down`] print it ([`Error::SeqTimeout`],
/// `display::Error::NotStopped`).
///
/// One value group per line, each under [`DIAG_LINE_MAX`]: what ended it
/// (`what`) with the time waited and the polls; `FGENABLE` and `FGENSTS`;
/// the raw `DISPIRQ0_INTERRUPTSTATUS0`; the frame counter at the start and
/// the end; its frozen/moving verdict; `FGTIMESTAMP` at the start with its
/// frame and line index; at the end; then the +0x201C, +0x2020 and
/// +0x2B0008 words ([`dpu::StopReads`]), one line each. The timeout adds
/// the block's lock and enable words ([`log_disp_irq0_lock`]).
pub fn log_stop_wait(env: &impl Env, what: &str, fg: &dpu::FgStatus, w: &dpu::StopWait) {
    ylog!(env, Err, "verdin-imx95 X12: {} after {} us ({} polls)", what, w.waited_us, w.polls);
    ylog!(env, Err, "verdin-imx95 X12: FGENABLE {} FGENSTS {:#x}", fg.fgenable, fg.fgensts);
    ylog!(env, Err, "verdin-imx95 X12: DISPIRQ0 INTERRUPTSTATUS0 {:#010x}", w.irq);
    ylog!(env, Err, "verdin-imx95 X12: frame counter {} -> {} ({} frames)", w.frame_start(), w.frame_end(), w.frames());
    ylog!(env, Err, "verdin-imx95 X12: {}", w.verdict());
    ylog!(
        env,
        Err,
        "verdin-imx95 X12: FGTIMESTAMP start 0x{:08x} (frame {} line {})",
        w.ts_start,
        w.frame_start(),
        w.line_start()
    );
    ylog!(
        env,
        Err,
        "verdin-imx95 X12: FGTIMESTAMP end 0x{:08x} (frame {} line {})",
        w.ts_end,
        w.frame_end(),
        w.line_end()
    );
    ylog!(env, Err, "verdin-imx95 X12: DPU+0x201C SEERIS_DISPLAY_STATIC {:#010x}", w.reads.display_static);
    ylog!(env, Err, "verdin-imx95 X12: DPU+0x2020 EXTDST0_STATIC {:#010x}", w.reads.extdst0_static);
    ylog!(env, Err, "verdin-imx95 X12: DPU+0x2B0008 FGSTCTRL {:#010x}", w.reads.fgstctrl);
}

/// The down's error in one line under [`DIAG_LINE_MAX`], for the caller
/// that turns it into an errno (`ffi::imx95_lvds::down_on`). The two wait
/// failures go by name only: their `Debug` form carries the whole
/// [`dpu::StopWait`] and ran past the console's line, and
/// [`log_stop_wait`] has printed those values one group per line. Any
/// other error is short and is printed whole.
pub fn log_down_error(env: &impl Env, e: &Error) {
    match e {
        Error::SeqTimeout { .. } => {
            ylog!(env, Err, "verdin-imx95 X12: the down stopped: SeqTimeout (the wait: lines above)")
        }
        Error::Display(display::Error::NotStopped(_)) => {
            ylog!(env, Err, "verdin-imx95 X12: the down stopped: NotStopped (the wait: lines above)")
        }
        e => ylog!(env, Err, "verdin-imx95 X12: the down stopped: {:?}", e),
    }
}

/// The backlight off, FrameGen0 stopped, the LDB down, then stream 0 and the
/// display's power (the LDB PLL and DISPLAY).
///
/// FrameGen0 is stopped first as Linux stops it (NXP's `dpu95-crtc.c`
/// `dpu95_crtc_disable`; upstream `dc-crtc.c` `dc_crtc_atomic_disable` has
/// the same steps for the i.MX 8QXP), which is step 0 of the stop ladder:
/// 1. `enable_irq(dec_seq_complete_irq)`: [`SEQ_COMPLETE0`] enabled in the
///    display engine 0 interrupt block ([`DISP_IRQ0`]), a stale one cleared
///    first;
/// 2. `dpu95_fg_disable`: `FGENABLE` = 0 and nothing else, no `FGSLR`
///    shadow token (Linux writes that token only in `atomic_enable` and
///    `atomic_flush`, never at the disable);
/// 3. `DPU95_CRTC_WAIT_FOR_COMPLETION_TIMEOUT(dec_seq_complete_done)`: the
///    bit polled in that block's `INTERRUPTSTATUS0`, up to
///    [`SEQ_COMPLETE_BUDGET_US`] (200 ms of Linux's 1 s), cleared when seen;
/// 4. `disable_irq`: the bit masked again;
/// 5. `dpu95_fg_disable_clock`: only then the pixel clock (the LDB) goes.
///
/// The board (f3c96af4, U28) never got past 3: FrameGen0 ran on at 60 Hz
/// after `FGENABLE` = 0. So between 4 and 5 the down judges FrameGen0 by its
/// frame counter, and escalates ([`stop_ladder`]): after step 0 and after
/// each further [`dpu::StopStep`] it reads the frame index, waits
/// [`FRAME_CHECK_US`], reads it again, and prints one line, `X12: stop step
/// <n> <name>: ...` ([`log_stop_step`]). The first step whose counter stood
/// (in its window, or in a second window after `FGENSTS` read 0:
/// [`stop_ladder`]) ends the ladder with `X12: FrameGen0 stopped by step <n>
/// <name>`; the steps after it are not written. The steps add up (step n
/// runs with the writes of the steps before it), in
/// [`dpu::StopStep::LADDER`] order: 0 `linux`, 1 `token` (the `FGSLR`
/// shadow token), 2 `shden-off`, 3 `pipeline`, 4 `seq-trigger`, 5
/// `force-disable` (`FGSTCTRL.Force_Disable`, the fallback; the only one
/// that stopped FrameGen0 on the board, d6a14ec3). Step 0's wait, the six
/// windows and one second window take at most [`STOP_LADDER_BUDGET_US`]
/// (Linux's 1 s). `dpu::configure` clears `Force_Disable` in the next up.
///
/// Once a step stopped it, `FGENSTS` is waited for (`dpu::wait_stopped`),
/// then the LDB's clocks are gated and stream 0 and the power go
/// (`display::stop`): the down returns `Ok`. When `FGENSTS` still reads
/// running the LDB is still brought down and `display::Error::NotStopped`
/// comes back; the power stays on then. When no step stops it nothing
/// more is touched: no LDB register is written, the LDB and the power stay
/// on, and [`Error::SeqTimeout`] comes back (step 0's wait in it), after
/// [`log_stop_wait`]'s report and the DISPIRQ0 lock lines. The LDB's
/// `LVDS_PHY_CLOCK_CONTROL` gate (0x1E) is never written before a step froze
/// the counter: the pixel clock comes through the LDB, and a counter judged
/// without it says nothing.
///
/// Before the wait `DISPIRQ0_LOCKSTATUS` is read, and
/// `DISPIRQ0_INTERRUPTENABLE0` is read back after step 1's write
/// ([`IrqLock`], [`log_disp_irq0_lock`]). A locked block is reported and
/// left locked, as Linux leaves it ([`disp_irq_lock`]); the wait still
/// runs, since the read of the status word is not a write the lock stops.
///
/// The disable latches only with ExtDst0 the display master, which
/// `dpu::configure` sets in [`display_up`]'s prepare ([`EXTDST_MASTER`]);
/// before step 2 the DomainMask lock and the two words are read back and
/// logged ([`log_master`]). Right after `FGENABLE` = 0, `FGENABLE`, `FGENSTS`
/// and `FGSTCTRL` are read and printed on one line ([`log_disable_reads`]),
/// before the first poll.
pub fn display_down<T: Transport>(
    t: &mut T,
    m: &impl Mmio,
    env: &impl Env,
    cfg: &Config,
    stream: &Stream0,
) -> Result<(), Error> {
    backlight_off(t, m, cfg)?;
    let mut delay = |us: u32| env.busy_wait_us(us);
    let base = cfg.display.dpu;
    let irq0 = base + DISP_IRQ0 as usize;
    let enable = irq0 + disp_irq::INTERRUPTENABLE0 as usize;
    let clear = irq0 + disp_irq::INTERRUPTCLEAR0 as usize;
    let status = irq0 + disp_irq::INTERRUPTSTATUS0 as usize;
    // the block's protection, before anything is written to it
    let lockstatus = m.read32(irq0 + disp_irq_lock::LOCKSTATUS as usize);
    // 1: a sequence complete left from before is not this stop's; the event
    // enabled as Linux's enable_irq leaves it (nothing else of ours is
    // enabled in this block, so the word is written, not read back)
    m.write32(clear, SEQ_COMPLETE0);
    m.write32(enable, SEQ_COMPLETE0);
    // whether the enable was taken: a locked block drops the write
    let lock = IrqLock { lockstatus, enable: m.read32(enable) };
    log_disp_irq0_lock(env, &lock, false);
    // whether the disable can latch: ExtDst0 the display master
    log_master(env, m, base, "before the stop");
    // 2: FrameGen0 off, no shadow token (dpu::stop's one write): step 0
    dpu::stop(m, base);
    // whether the write was taken, read before anything else
    let taken = dpu::disable_reads(m, base);
    ylog!(env, Inf, "verdin-imx95 LVDS down: FGENABLE 0 (no FGSLR token)");
    log_disable_reads(env, &taken);
    ylog!(env, Inf, "verdin-imx95 LVDS down: waiting up to {} us for SeqComplete0", SEQ_COMPLETE_BUDGET_US);
    ylog!(
        env,
        Inf,
        "verdin-imx95 LVDS down: polling DISPIRQ0 at DPU+{:#x} bit 20",
        DISP_IRQ0 + disp_irq::INTERRUPTSTATUS0
    );
    // the frame counter once FrameGen0 was told to stop, so a timeout tells
    // a frozen counter (no pixel clock) from a moving one
    let ts_start = dpu::fg_timestamp(m, base);
    // 3: FrameGen0's sequence complete, polled as dpu's waits poll
    let mut waited = 0;
    let mut polls = 0;
    let (wait, seq) = loop {
        let irq = m.read32(status);
        polls += 1;
        let done = irq & SEQ_COMPLETE0 != 0;
        if done || waited >= SEQ_COMPLETE_BUDGET_US {
            let ts_end = dpu::fg_timestamp(m, base);
            let reads = dpu::stop_reads(m, base);
            if done {
                m.write32(clear, SEQ_COMPLETE0);
            }
            break (dpu::StopWait { waited_us: waited, polls, ts_start, ts_end, irq, reads }, done);
        }
        delay(dpu::POLL_STEP_US);
        waited += dpu::POLL_STEP_US;
    };
    // 4: masked again
    m.write32(enable, 0);
    if seq {
        ylog!(env, Inf, "verdin-imx95 LVDS down: SeqComplete0 after {} us ({} polls)", wait.waited_us, wait.polls);
    } else {
        let comctrl = m.read32(base + r::IRQ_INTERRUPTSTATUS0 as usize);
        ylog!(env, Err, "verdin-imx95 LVDS down: no SeqComplete0 in {} us: COMCTRL {:#010x}", waited, comctrl);
    }
    // the ladder: step 0 judged, then the candidates until one freezes the
    // frame counter, while the pixel clock still runs
    if stop_ladder(m, env, base).is_none() {
        let comctrl = m.read32(base + r::IRQ_INTERRUPTSTATUS0 as usize);
        let fg = dpu::fg_status(m, base);
        ylog!(env, Err, "verdin-imx95 LVDS down: no stop step froze FrameGen0");
        ylog!(env, Err, "verdin-imx95 LVDS down: FGCHSTAT {:#x}", fg.fgchstat);
        ylog!(env, Err, "verdin-imx95 LVDS down: the LDB and the power stay on");
        let what = if seq { "SeqComplete0 but no stop" } else { "no SeqComplete0" };
        log_stop_wait(env, what, &fg, &wait);
        log_disp_irq0_lock(env, &lock, true);
        return Err(Error::SeqTimeout { wait, comctrl, fg });
    }
    let stopped = dpu::wait_stopped(m, base, display::STOP_WAIT_US, &mut delay).map_err(display::Error::NotStopped);
    ylog!(
        env,
        Inf,
        "verdin-imx95 LVDS down: frame {} -> {}, FGENSTS {}",
        wait.frame_start(),
        wait.frame_end(),
        if stopped.is_ok() { "stopped" } else { "running" }
    );
    if let Err(display::Error::NotStopped(fg)) = &stopped {
        if let Some(w) = &fg.stop {
            log_stop_wait(env, "FrameGen0 still running", fg, w);
        }
    }
    // 5: the pixel clock goes
    ldb::down(m, cfg.ldb);
    // the pixel link off, the power; no second wait when the first failed
    match stopped {
        Ok(w) => {
            ylog!(env, Inf, "verdin-imx95 X12: FrameGen0 stopped after {} us ({} polls)", w.waited_us, w.polls);
            ylog!(env, Inf, "verdin-imx95 X12: frame counter {} -> {}", w.frame_start(), w.frame_end());
            ylog!(env, Inf, "verdin-imx95 X12: FGTIMESTAMP 0x{:08x} -> 0x{:08x}", w.ts_start, w.ts_end);
            display::stop(t, m, &cfg.display, stream, &mut delay).map_err(Error::Display)
        }
        Err(e) => Err(Error::Display(e)),
    }
}
