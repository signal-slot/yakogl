// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PU power domains of the i.MX 8M Nano General Power Controller (GPC):
//! the power-up of a domain and its ADB400 handshake.
//!
//! The GPC is the GPCv2 block of the i.MX 8M Plus (`soc::imx8mp::gpc`) at
//! other offsets ([`super::regs::gpc`]): Linux drives both with one
//! sequence (`imx_pgc_power_up` [L:gpcv2.c:316-424]) over per-SoC register
//! tables. The power-up, as that function and the reference manual's
//! example (RM 5.2.9.4 "Example Code 4" [RM:605]) give it:
//! 1. map the domain to the A53 (`GPC_PGC_CPU_MAPPING` [RM:605]; the
//!    domain table's `.map` bit, which `imx_pgc_domain_probe` sets [L:gpcv2.c:1353-1355]);
//! 2. set its bit in `GPC_PU_PGC_SW_PUP_REQ` and wait for it to self-clear
//!    (`regmap_read_poll_timeout(... !(reg_val & domain->bits.pxx) ...,
//!    USEC_PER_MSEC)` [L:gpcv2.c:350-365]);
//! 3. clear `PCR` in the PGC's control register [L:gpcv2.c:367-371]; and
//!    clear `PSR` if it was set (the GPCv2 PGC's status bit,
//!    [`super::regs::gpc::PGC_SR_PSR`]);
//! 4. raise the ADB400 power-down requests (active low) and wait for the
//!    acknowledges ([`adb_request_up`], [`adb_wait_up`]). Linux raises the
//!    request bits together and only waits 5 us [L:gpcv2.c:378-406] (its
//!    comment: the acknowledge needs a BLK-CTL bus clock enable on SoCs that
//!    have one); the RM's GPUMIX example sets bit 11, then bit 9, and waits
//!    for the acknowledges in bits 29 and 27 [RM:605]. The i.MX 8M Nano has
//!    no BLK_CTRL for the GPU (note section 1.4), so this module follows the
//!    RM: the requests one after the other, then a bounded wait for both
//!    acknowledges.
//!
//! What the i.MX 8M Plus module does and this one does not: read the
//! `A53_PU_PGC_PUP_STATUS` registers after a trigger. Their i.MX 8M Nano
//! offsets are in no source read for this module, and Linux does not read
//! them on any SoC; a trigger that self-clears is taken as done.
//!
//! The waits are bounded by [`POLL_US`], Linux's `USEC_PER_MSEC`
//! [L:gpcv2.c:361].
//!
//! The mapping, trigger and handshake registers hold every domain's bit, and
//! the display's DISPMIX will be powered through them too; so the
//! sequences run under one lock with this CPU's interrupts masked, as in
//! `soc::imx8mp::gpc`.

use core::sync::atomic::{AtomicBool, Ordering};

use super::regs::gpc;
use crate::env::Env;
use crate::errno::ETIMEDOUT;
use crate::mmio::Mmio;

/// One PU power domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PuDomain {
    pub name: &'static str,
    /// Its bit in `PU_PGC_SW_PUP_REQ` / `_PDN_REQ`.
    pub trigger: u32,
    /// Its bit in `PGC_CPU_A53_MAPPING`.
    pub a53_map: u32,
    /// Its PGC index (`GPC_PGC_CTRL(n)`).
    pub pgc: u32,
    /// The ADB400 power-down request bits in `PU_PWRHSK`, in the order they
    /// are raised (empty: no bridge).
    pub hsk_req: &'static [u32],
    /// The ADB400 acknowledge bits; all of them read 1 once the bridges are
    /// up.
    pub hsk_ack: u32,
}

/// GPUMIX, the GPU's only domain on this SoC (`IMX8MN_POWER_DOMAIN_GPUMIX`
/// [L:gpcv2.c:1257-1269]; the GPU node's `power-domains = <&pgc_gpumix>`
/// [L:imx8mn.dtsi:1290]).
pub const GPUMIX: PuDomain = PuDomain {
    name: "gpumix",
    trigger: gpc::GPUMIX_SW_PXX_REQ,
    a53_map: gpc::GPUMIX_A53_DOMAIN,
    pgc: gpc::GPUMIX_PGC,
    hsk_req: &[gpc::GPUMIX_HSK_REQN_FIRST, gpc::GPUMIX_HSK_REQN_SECOND],
    hsk_ack: gpc::GPUMIX_HSK_ACKN,
};

/// The bound on every wait, in microseconds (Linux's `USEC_PER_MSEC`).
pub const POLL_US: u32 = 1000;

/// Why a GPC operation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    /// The power-up trigger did not self-clear.
    PupTimeout,
    /// The ADB400 acknowledges did not all follow the requests; the value is
    /// the acknowledge bits that read 1.
    AdbTimeout(u32),
}

impl Fail {
    pub fn errno(self) -> i32 {
        -ETIMEDOUT
    }
}

/// What [`power_up`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerUp {
    /// `PSR` read 1 before the power-up: the domain had been powered down.
    pub was_down: bool,
}

static LOCK: AtomicBool = AtomicBool::new(false);

/// Held while a sequence writes the shared registers (the module text).
struct Locked {
    #[cfg(all(target_arch = "aarch64", target_os = "none"))]
    daif: u64,
}

fn lock() -> Locked {
    #[cfg(all(target_arch = "aarch64", target_os = "none"))]
    let daif = {
        let d: u64;
        // SAFETY: reads DAIF and masks IRQs on this CPU; restored on drop.
        unsafe { core::arch::asm!("mrs {}, daif", "msr daifset, #2", out(reg) d, options(nomem, nostack)) };
        d
    };
    while LOCK.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    Locked {
        #[cfg(all(target_arch = "aarch64", target_os = "none"))]
        daif,
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        LOCK.store(false, Ordering::Release);
        #[cfg(all(target_arch = "aarch64", target_os = "none"))]
        // SAFETY: puts back the DAIF lock() read.
        unsafe {
            core::arch::asm!("msr daif, {}", in(reg) self.daif, options(nomem, nostack))
        };
    }
}

fn poll(m: &impl Mmio, env: &impl Env, addr: usize, mask: u32, want: u32) -> bool {
    for _ in 0..POLL_US {
        if m.read32(addr) & mask == want {
            return true;
        }
        env.busy_wait_us(1);
    }
    m.read32(addr) & mask == want
}

fn set_bits(m: &impl Mmio, addr: usize, bits: u32) {
    let v = m.read32(addr);
    if v & bits != bits {
        m.write32(addr, v | bits);
    }
}

fn clear_bits(m: &impl Mmio, addr: usize, bits: u32) {
    let v = m.read32(addr);
    if v & bits != 0 {
        m.write32(addr, v & !bits);
    }
}

/// Power a domain up (steps 1-3 of the module text); the handshake is
/// [`adb_request_up`]'s and [`adb_wait_up`]'s.
pub fn power_up(m: &impl Mmio, gpc_base: usize, env: &impl Env, d: &PuDomain) -> Result<PowerUp, Fail> {
    let _locked = lock();
    let sr = gpc_base + gpc::pgc_sr(d.pgc) as usize;
    let was_down = m.read32(sr) & gpc::PGC_SR_PSR != 0;
    set_bits(m, gpc_base + gpc::PGC_CPU_A53_MAPPING as usize, d.a53_map);
    let pup = gpc_base + gpc::PU_PGC_SW_PUP_REQ as usize;
    m.write32(pup, m.read32(pup) | d.trigger);
    if !poll(m, env, pup, d.trigger, 0) {
        return Err(Fail::PupTimeout);
    }
    clear_bits(m, gpc_base + gpc::pgc_ctrl(d.pgc) as usize, gpc::PGC_CTRL_PCR);
    if was_down {
        // write 1 to clear
        m.write32(sr, gpc::PGC_SR_PSR);
    }
    Ok(PowerUp { was_down })
}

/// Raise the domain's ADB400 requests, one write per bit in
/// [`PuDomain::hsk_req`]'s order (the module text's step 4).
pub fn adb_request_up(m: &impl Mmio, gpc_base: usize, d: &PuDomain) {
    let _locked = lock();
    for &r in d.hsk_req {
        set_bits(m, gpc_base + gpc::PU_PWRHSK as usize, r);
    }
}

/// Wait until every acknowledge bit of the domain reads 1. A domain without
/// a bridge passes.
pub fn adb_wait_up(m: &impl Mmio, gpc_base: usize, env: &impl Env, d: &PuDomain) -> Result<(), Fail> {
    let h = gpc_base + gpc::PU_PWRHSK as usize;
    if d.hsk_ack == 0 || poll(m, env, h, d.hsk_ack, d.hsk_ack) {
        return Ok(());
    }
    Err(Fail::AdbTimeout(m.read32(h) & d.hsk_ack))
}
