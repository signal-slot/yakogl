// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The RK3572's Z1 (Forlinx OK3572-C, Mali-G310, issue #27010): the SoC's
//! part of the Mali bring-up, as [`super::nanopc_t6_fw::Power`] takes it.
//! Everything after it (Z2's AS0, the CSF firmware's boot, the group) is the
//! same code as on the NanoPC-T6 and the Verdin iMX95
//! ([`super::nanopc_t6_fw::fw_up_on`], [`super::nanopc_t6_osal::Osal::up_on`])
//! over the GPU's registers alone.
//!
//! The run ([`Rk3572Power`]):
//! 1. [`power_up`]: the steps of [`rk3572::gpu_up`] in its order, each
//!    kept in the record as it ends: PD_GPU's and the CRU's words as found,
//!    PD_GPU on ([`rk3572::pd_gpu_on`]), the CRU gates
//!    ([`rk3572::gpu_gates_open`]), the SCMI clock over SMC
//!    ([`rk3572::gpu_clock_on`]), the CRU's words after. A refusal stops the
//!    run before any GPU register is read ([`Stop::Power`]); what was read
//!    and switched before it stays in the record.
//! 2. The hand-over hook, with the record so far.
//! 3. [`mali::probe`]: `GPU_ID`, the soft reset, the identity again, the L2.
//!
//! The shape is the NanoPC-T6's (a PMU domain, CRU gates, a QoS block), with
//! two differences in what the board half hands in: SYS_GRF and the SCMI
//! channel's shared memory are mapped beside the CRU and the PMU, and the
//! image's SMC conduit is an argument. No supply step: `vdd_gpu_s0` is
//! always on in the board's device tree (docs/notes/pre-study-ok3572-c.md,
//! section 1.2). No take-over of a GPU found running: the route here is
//! U-Boot's `go` after a reset, and Rockchip's U-Boot has no GPU code for
//! this SoC (soc::rk3572's header); a domain found on gets the soft reset
//! of step 3 like any other.
//!
//! The GPU's block and interrupts (Rockchip kernel develop-6.12 at
//! 470f9dccbdc4, arch/arm64/boot/dts/rockchip/rk3572.dtsi: `reg` :5449,
//! `interrupts` and their names :5450-5453; the board's live device tree
//! reads the same, the pre-study's section 1.2).

use crate::firmware::scmi;
use crate::gpu::mali::{self, Ident, L2On, ProbeStop, Reset};
use crate::mmio::Mmio;
use crate::soc::rk3572::{self, Bases, ClockError, ClockStep, GpuClock, GpuCru, PdGpuRegs, PdSwitch, SmcShmem};

use super::nanopc_t6_fw::Power;

/// The GPU's register block: `reg = <0x2d000000 0x200000>`.
pub const GPU_BASE: usize = rk3572::GPU_BASE;
pub const GPU_SIZE: usize = 0x20_0000;
/// The least GPU mapping the bring-up and the OSAL need (the doorbells up
/// to the one group's, as on the Verdin iMX95).
pub const GPU_MAP_MIN: usize = crate::gpu::mali::csf::doorbell(2);
const _: () = assert!(GPU_MAP_MIN <= GPU_SIZE);

/// The GIC SPIs of the GPU node (`interrupt-names` "GPU", "MMU", "JOB").
/// The OSAL polls; nothing here takes them.
pub const IRQ_GPU: u32 = 334;
pub const IRQ_MMU: u32 = 332;
pub const IRQ_JOB: u32 = 333;

/// Which step stopped the run. The GPU's own stops keep the NanoPC-T6's
/// numbers, so the OSAL's line names them alike; the SoC's power-on is
/// `YD_RK3572_GPU_STOP_POWER`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Stop {
    /// Every step ran: the GPU on, `GPU_ID` read, reset done, L2 ready.
    #[default]
    None = 0,
    /// `GPU_ID` names no GPU the Mali kernel side takes (the detail).
    UnsupportedGpu = 6,
    /// The soft reset did not complete (`refusal` the [`mali::MaliRefusal`]).
    Reset = 7,
    /// The L2 did not come up (`refusal` the [`mali::MaliRefusal`]).
    L2 = 8,
    /// The SoC's power-on stopped: `refusal` and `detail` are
    /// [`PowerError::code`]'s.
    Power = 16,
}

/// Where [`power_up`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerError {
    /// PD_GPU's switch ([`rk3572::PdError`]).
    Domain(rk3572::PdError),
    /// A CRU gate stayed gated: its bit of `CLKGATE_CON(84)` and the word.
    Gate { bit: u32, read: u32 },
    /// The SCMI clock.
    Clock(ClockError),
}

/// The refusal numbers of the SCMI clock's causes ([`PowerError::code`]).
pub const REFUSAL_GATE: u32 = 20;
pub const REFUSAL_SCMI_TRANSPORT: u32 = 30;
pub const REFUSAL_SCMI_STATUS: u32 = 31;
pub const REFUSAL_SCMI_MALFORMED: u32 = 32;
pub const REFUSAL_SCMI_TOO_LONG: u32 = 33;
pub const REFUSAL_RATE: u32 = 34;

/// The SCMI clock message of `step`, as the protocol numbers it.
pub const fn clock_message(step: ClockStep) -> u8 {
    match step {
        ClockStep::RateSet => scmi::CLOCK_RATE_SET,
        ClockStep::RateGet => scmi::CLOCK_RATE_GET,
        ClockStep::Enable | ClockStep::Disable => scmi::CLOCK_CONFIG_SET,
    }
}

impl PowerError {
    /// One refusal number per cause and the value it is about:
    /// 2..=10 PD_GPU's [`rk3572::PdRefusal`] (the word polled, read last);
    /// [`REFUSAL_GATE`] a gate that stayed gated (its bit << 32 | the word);
    /// [`REFUSAL_SCMI_TRANSPORT`] the SMC channel refused (the message
    /// << 32 | the transport's code, `rk3572::smt::ERR_*`);
    /// [`REFUSAL_SCMI_STATUS`] the firmware answered a non-zero status (the
    /// message << 32 | the status); [`REFUSAL_SCMI_MALFORMED`] and
    /// [`REFUSAL_SCMI_TOO_LONG`] a reply or a request the client refuses
    /// (the message << 32); [`REFUSAL_RATE`] a rate read back that
    /// [`rk3572::rate_accepted`] refuses (the rate, Hz).
    pub fn code(&self) -> (u32, u64) {
        let at = |s: ClockStep, v: u32| u64::from(clock_message(s)) << 32 | u64::from(v);
        match *self {
            PowerError::Domain(e) => (e.why as u32, u64::from(e.read)),
            PowerError::Gate { bit, read } => (REFUSAL_GATE, u64::from(bit) << 32 | u64::from(read)),
            PowerError::Clock(ClockError::Scmi(s, scmi::Error::Transport(c))) => {
                (REFUSAL_SCMI_TRANSPORT, at(s, c as u32))
            }
            PowerError::Clock(ClockError::Scmi(s, scmi::Error::Status(c))) => (REFUSAL_SCMI_STATUS, at(s, c as u32)),
            PowerError::Clock(ClockError::Scmi(s, scmi::Error::Malformed)) => (REFUSAL_SCMI_MALFORMED, at(s, 0)),
            PowerError::Clock(ClockError::Scmi(s, scmi::Error::TooLong)) => (REFUSAL_SCMI_TOO_LONG, at(s, 0)),
            PowerError::Clock(ClockError::Rate(hz)) => (REFUSAL_RATE, hz),
        }
    }
}

/// What [`power_up`] read and did, each part filled as its step ended. The
/// parts after a refusal stay at their defaults.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerUp {
    /// PD_GPU's words and the GPU's CRU words before anything was written.
    pub pd_before: PdGpuRegs,
    pub cru_before: GpuCru,
    /// `Some` once PD_GPU read on.
    pub pd: Option<PdSwitch>,
    /// `Some` once every gate read open: the `CLKGATE_CON(84)` bits opened.
    pub opened: Option<u32>,
    /// `Some` once the SCMI clock answered with an accepted rate.
    pub clock: Option<GpuClock>,
    /// The CRU's words after the clock was on (what the BL31 changed).
    pub cru_after: GpuCru,
    /// x0 of the last SMC (0: the firmware took the call).
    pub smc_x0: u64,
    pub error: Option<PowerError>,
}

impl PowerUp {
    /// Every step ran.
    pub const fn on(&self) -> bool {
        self.clock.is_some() && self.error.is_none()
    }
}

/// A step of [`power_up`], named to the progress hook before it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Step {
    /// PD_GPU's switch (PMU and SYS_GRF words only).
    Domain = 1,
    /// The CRU gates.
    Gates = 2,
    /// The SCMI clock: three SMCs into the BL31.
    Clock = 3,
}

/// The GPU on, before its first register read: [`rk3572::gpu_up`]'s steps
/// in its order (PD_GPU, the CRU gates, the SCMI clock at
/// [`rk3572::DEFAULT_RATE_HZ`]) over the blocks at `b` and the SCMI channel
/// mapped at `shmem`, with the record kept step by step so a refusal still
/// says what was found before it. `smc` is the image's conduit (x0 = the
/// function id, x1..x7 = 0, returns x0). `on_step` is called before each
/// step with the record so far: the image prints a line there, so a run
/// that hangs inside a step (an SMC that does not return) is located from
/// the console.
pub fn power_up(
    m: &impl Mmio,
    b: &Bases,
    shmem: usize,
    smc: &mut impl FnMut(u32) -> u64,
    delay_us: &mut impl FnMut(u32),
    on_step: &mut impl FnMut(Step, &PowerUp),
) -> PowerUp {
    let mut o = PowerUp { pd_before: PdGpuRegs::read(m, b), cru_before: GpuCru::read(m, b.cru), ..PowerUp::default() };
    on_step(Step::Domain, &o);
    match rk3572::pd_gpu_on(m, b, None, delay_us) {
        Ok(pd) => o.pd = Some(pd),
        Err(e) => {
            o.error = Some(PowerError::Domain(e));
            return o;
        }
    }
    on_step(Step::Gates, &o);
    match rk3572::gpu_gates_open(m, b.cru) {
        Ok(opened) => o.opened = Some(opened),
        Err((gate, read)) => {
            o.error = Some(PowerError::Gate { bit: gate.bit, read });
            return o;
        }
    }
    on_step(Step::Clock, &o);
    let mut c = scmi::Client::new(SmcShmem::new(m, shmem, smc));
    let r = rk3572::gpu_clock_on(&mut c, rk3572::DEFAULT_RATE_HZ);
    o.smc_x0 = c.transport.last_x0;
    match r {
        Ok(clock) => o.clock = Some(clock),
        Err(e) => {
            o.error = Some(PowerError::Clock(e));
            return o;
        }
    }
    o.cru_after = GpuCru::read(m, b.cru);
    o
}

/// The rate CLOCK_RATE_GET reads for the GPU's SCMI clock, with nothing
/// set: what the BL31 holds at the moment (the probe reads it before the
/// power-on and after it).
pub fn clock_rate(m: &impl Mmio, shmem: usize, smc: &mut impl FnMut(u32) -> u64) -> Result<u64, PowerError> {
    let mut c = scmi::Client::new(SmcShmem::new(m, shmem, smc));
    c.clock_rate_get(rk3572::SCMI_CLK_GPU).map_err(|e| PowerError::Clock(ClockError::Scmi(ClockStep::RateGet, e)))
}

/// Everything the run read, in the order it read it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuUp {
    pub power: PowerUp,
    pub ident: Ident,
    pub reset: Reset,
    /// After the reset.
    pub ident_after_reset: Ident,
    pub l2: L2On,
    pub stop: Stop,
    /// The refusal number of the step that stopped, 0 otherwise.
    pub refusal: u32,
    /// The value the refusal is about.
    pub detail: u64,
}

impl GpuUp {
    fn stopped(&mut self, stop: Stop, refusal: u32, detail: u64) {
        self.stop = stop;
        self.refusal = refusal;
        self.detail = detail;
    }
}

/// The RK3572's power step: the blocks at `b`, the SCMI channel's shared
/// memory at `shmem`, the image's SMC conduit and its progress hook
/// ([`power_up`]'s `on_step`).
pub struct Rk3572Power<S: FnMut(u32) -> u64, F: FnMut(Step, &PowerUp)> {
    pub b: Bases,
    pub shmem: usize,
    pub smc: S,
    pub on_step: F,
}

impl<S: FnMut(u32) -> u64, F: FnMut(Step, &PowerUp)> Power for Rk3572Power<S, F> {
    type Record = GpuUp;

    fn up(
        &mut self,
        m: &impl Mmio,
        gpu: usize,
        delay_us: &mut impl FnMut(u32),
        on_handover: &mut impl FnMut(&GpuUp),
    ) -> GpuUp {
        let mut o = GpuUp {
            power: power_up(m, &self.b, self.shmem, &mut self.smc, delay_us, &mut self.on_step),
            ..GpuUp::default()
        };
        if let Some(e) = o.power.error {
            let (refusal, detail) = e.code();
            o.stopped(Stop::Power, refusal, detail);
            return o;
        }
        on_handover(&o);

        // the GPU's own part: the GPU's registers only from here on
        let mut p = mali::Probe::default();
        let r = mali::probe(m, gpu, delay_us, &mut p);
        (o.ident, o.reset, o.ident_after_reset, o.l2) = (p.ident, p.reset, p.ident_after_reset, p.l2);
        match r {
            Ok(_) => {}
            Err(ProbeStop::Unsupported(_)) => o.stopped(Stop::UnsupportedGpu, 0, u64::from(o.ident.gpu_id)),
            Err(ProbeStop::Reset(why, raw)) => o.stopped(Stop::Reset, why as u32, u64::from(raw)),
            Err(ProbeStop::L2(why, v)) => o.stopped(Stop::L2, why as u32, v),
        }
        o
    }

    fn ident(g: &GpuUp) -> Ident {
        g.ident_after_reset
    }

    fn stopped(g: &GpuUp) -> Option<(u32, u32, u64)> {
        (g.stop != Stop::None).then_some((g.stop as u32, g.refusal, g.detail))
    }
}

#[cfg(test)]
mod tests;
