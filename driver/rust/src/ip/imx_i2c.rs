// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! NXP's classic i.MX I2C controller (`fsl,imx21-i2c`) as a polled master,
//! for the ADV7535 HDMI bridge of the i.MX 8M Nano EVK (yakogl board name
//! imx8mn). The bus number, base address, root clock, pins and clock gate
//! are the caller's. LPI2C is a different block and is not handled here.
//!
//! Sources. IMX8MNRM itself could not be read for this item (NXP gives it
//! out only after a login, and no copy was on the build machine). The facts
//! below come from NXP's own files instead, which are written from that
//! manual and are BSD-3-Clause. Only facts and file:line references are
//! taken from them; no code is copied:
//! - `H`: the MCUXpresso SDK device header
//!   `mcux-sdk/devices/MIMX8MN6/MIMX8MN6_ca53.h` (hal_nxp in the Zephyr
//!   workspace). Its banner reads "Reference manual: MX8MNRM, Rev.B,
//!   07/2019". It holds the register block, the bit fields and the base
//!   addresses.
//! - `S`: the SDK's driver for this block,
//!   `mcux-sdk-ng/drivers/ii2c/fsl_i2c.c` (same workspace). It holds the
//!   IFDR divider table and NXP's polled master sequences.
//! - The block is this one on the 8M Nano: U-Boot v2023.10
//!   `arch/arm/dts/imx8mn.dtsi:875-909` has I2C1..I2C4 at 0x30a2_0000 ..
//!   0x30a5_0000 with `compatible = "fsl,imx8mn-i2c", "fsl,imx21-i2c"`. H
//!   gives the same bases, and `imx8mn-evk.dtsi:160-161` runs I2C2 at
//!   400 kHz. The ADV7535 is `adv7535@3d` (docs/notes/pre-study-imx8mn-evk.md).
//!
//! Rules this driver follows, each with its source:
//! 1. Registers (H, `I2C_Type`): `IADR` 0x0, `IFDR` 0x4, `I2CR` 0x8, `I2SR`
//!    0xC and `I2DR` 0x10. Each is a 16-bit register at a 4-byte stride,
//!    and every field sits in the low byte, so this driver uses byte
//!    accesses ([`Mmio::read8`] / [`Mmio::write8`]), as U-Boot's
//!    `drivers/i2c/mxc_i2c.c:166-190` (`readb` / `writeb`) does.
//! 2. `I2CR` bits (H): IEN 7 (the block is enabled; no other I2CR bit acts
//!    without it), IIEN 6, MSTA 5 (0 to 1 sends a START and makes the block
//!    master; 1 to 0 sends a STOP), MTX 4 (transmit; always 1 for an address
//!    cycle), TXAK 3 (1 = no ACK after a received byte), RSTA 2 (repeated
//!    START).
//! 3. `I2SR` bits (H): ICF 7 (transfer complete), IAAS 6, IBB 5 (bus busy:
//!    set by a START, cleared by a STOP), IAL 4 (arbitration lost), SRW 2,
//!    IIF 1 (interrupt pending; it is set even while IIEN is 0), RXAK 0
//!    (1 = no ACK at the ninth clock). IIF and IAL are the only bits
//!    software clears, and they clear by writing 0 (S, `fsl_i2c.h:327-337`,
//!    `I2C_MasterClearStatusFlags`: `I2SR &= ~mask`).
//! 4. `IFDR.IC` (bits 5:0) picks the divider of the root clock from a
//!    64-entry table ([`DIVIDERS`], S:108-112). [`divider`] takes the
//!    smallest divider that does not exceed the requested bus rate.
//!    S:598-639 takes the nearest one instead, which can run the bus above
//!    the request. I2C sets the rate as a maximum, so this driver never
//!    rounds up. Init (S:484-515, `I2C_MasterInit`): I2CR = 0 first (block
//!    disabled), then IFDR, I2SR cleared, then IEN.
//! 5. START (S:641-669): IBB must be clear; set MSTA and MTX, then write
//!    the address byte (address << 1 | R/W) to I2DR. Repeated START
//!    (S:671-696): set RSTA and MTX while master, then the address byte.
//!    STOP (S:698-732): clear MSTA, MTX and TXAK, then wait for IBB to
//!    clear. Before writing the address, this driver also waits for IBB to
//!    be set after MSTA (a START sets IBB, rule 3), so that an arbitration
//!    loss at START is seen before any byte goes out.
//! 6. Each byte, address or data, ends with IIF set. Then IAL means the
//!    arbitration was lost and RXAK means the byte got no ACK (S:734-811).
//!    After IAL, S:243-260 clears the flag and resets the block by clearing
//!    IEN and setting it again. This driver does the same.
//! 7. Receive (S:813-892): clear MTX; set TXAK when only one byte is due;
//!    read I2DR once as a dummy to start the first byte. For each byte, wait
//!    for IIF and clear it. Before the last byte is read from I2DR, send the
//!    STOP, or the block clocks one more byte in. Before the byte ahead of
//!    the last is read, set TXAK, so that the last byte gets no ACK.
//!
//! Bus recovery ([`ImxI2c::recover`]). A bus stays busy (IBB set) when the
//! controller is not master either because its own state machine was left
//! mid-transfer, or because a target holds SDA low. The first case is
//! cleared from the controller: S resets the block with IEN 0 then 1
//! (rule 6). The second case needs nine SCL pulses driven with the pins
//! switched to GPIO, which takes the pin mux, and the pin mux is the
//! caller's. So `recover` resets the block and returns `-EBUSY` when IBB
//! stays set. The caller can then pulse SCL and call it again. The
//! manual's own wording for this procedure could not be checked (see
//! Sources).
//!
//! Errors are negative errnos, as in `ip::adv7535`: no ACK on the address
//! gives `-ENODEV` (the crate has no ENXIO; `ip::stm32_i2c` makes the same
//! choice), no ACK on a data byte `-EIO`, arbitration lost `-EAGAIN`, a busy
//! bus `-EBUSY`, a status bit that does not come within the poll limit
//! `-ETIMEDOUT`, and a bad rate or root clock `-EINVAL`. Every error ends
//! the transfer: a STOP if the block is still master, and a block reset
//! after an arbitration loss or a timeout.
//!
//! [`Adv7535Bus`] implements `ip::adv7535`'s bus (the [`Env`] trait). It maps
//! the bridge's four bus indexes to the same I2C addresses that
//! model_mp25_i2c.rs uses for the STM32MP257F-DK: 0x3d, 0x3c, 0x3f and 0x38.

use crate::env::{Env, Level};
use crate::errno;
use crate::ip::adv7535;
use crate::mmio::Mmio;

pub const IADR: usize = 0x00;
pub const IFDR: usize = 0x04;
pub const I2CR: usize = 0x08;
pub const I2SR: usize = 0x0c;
pub const I2DR: usize = 0x10;

pub const IFDR_IC: u8 = 0x3f;

pub const I2CR_IEN: u8 = 1 << 7;
pub const I2CR_IIEN: u8 = 1 << 6;
pub const I2CR_MSTA: u8 = 1 << 5;
pub const I2CR_MTX: u8 = 1 << 4;
pub const I2CR_TXAK: u8 = 1 << 3;
pub const I2CR_RSTA: u8 = 1 << 2;

pub const I2SR_ICF: u8 = 1 << 7;
pub const I2SR_IAAS: u8 = 1 << 6;
pub const I2SR_IBB: u8 = 1 << 5;
pub const I2SR_IAL: u8 = 1 << 4;
pub const I2SR_SRW: u8 = 1 << 2;
pub const I2SR_IIF: u8 = 1 << 1;
pub const I2SR_RXAK: u8 = 1 << 0;

/// The IFDR divider table: entry `IC` divides the root clock by
/// `DIVIDERS[IC]` (S:108-112).
pub const DIVIDERS: [u16; 64] = [
    30, 32, 36, 42, 48, 52, 60, 72, 80, 88, 104, 128, 144, 160, 192, 240, //
    288, 320, 384, 480, 576, 640, 768, 960, 1152, 1280, 1536, 1920, 2304, 2560, 3072, 3840, //
    22, 24, 26, 28, 32, 36, 40, 44, 48, 56, 64, 72, 80, 96, 112, 128, //
    160, 192, 224, 256, 320, 384, 448, 512, 640, 768, 896, 1024, 1280, 1536, 1792, 2048,
];

/// The fastest bus rate this driver programs: fast mode, the rate the EVK
/// runs I2C2 at (`imx8mn-evk.dtsi:161`).
pub const MAX_SPEED_HZ: u32 = 400_000;

/// The default number of status polls before a timeout. One byte takes 9
/// SCL periods, which is 90 us at 100 kHz. A register read on the A53 takes
/// well under a microsecond, so this limit covers a byte with a wide margin.
pub const POLL_LIMIT: u32 = 1_000_000;

/// What [`divider`] chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Divider {
    /// The IFDR.IC value.
    pub ic: u8,
    /// The root clock divided by this is the bus rate.
    pub div: u16,
}

impl Divider {
    /// The bus rate in Hz (truncated).
    pub fn rate_hz(&self, clock_hz: u32) -> u32 {
        clock_hz / u32::from(self.div)
    }
}

/// The smallest divider of [`DIVIDERS`] whose rate does not exceed
/// `speed_hz`, at the lowest IC when two entries have the same divider (rule
/// 4). Returns `-EINVAL` for a zero clock, a speed of 0 or above
/// [`MAX_SPEED_HZ`], or a root clock too fast for the largest divider.
pub fn divider(clock_hz: u32, speed_hz: u32) -> Result<Divider, i32> {
    if clock_hz == 0 || speed_hz == 0 || speed_hz > MAX_SPEED_HZ {
        return Err(-errno::EINVAL);
    }
    let need = clock_hz.div_ceil(speed_hz);
    let mut best: Option<Divider> = None;
    for (ic, &div) in DIVIDERS.iter().enumerate() {
        if u32::from(div) < need {
            continue;
        }
        if best.is_none_or(|b| div < b.div) {
            best = Some(Divider { ic: ic as u8, div });
        }
    }
    best.ok_or(-errno::EINVAL)
}

/// One controller at `base`.
pub struct ImxI2c<'a, M: Mmio> {
    m: &'a M,
    base: usize,
    poll_limit: u32,
}

impl<'a, M: Mmio> ImxI2c<'a, M> {
    pub fn new(m: &'a M, base: usize) -> Self {
        ImxI2c { m, base, poll_limit: POLL_LIMIT }
    }

    /// The same, with `limit` status polls before a timeout.
    pub fn with_poll_limit(m: &'a M, base: usize, limit: u32) -> Self {
        ImxI2c { m, base, poll_limit: limit.max(1) }
    }

    fn rd(&self, off: usize) -> u8 {
        self.m.read8(self.base + off)
    }

    fn wr(&self, off: usize, v: u8) {
        self.m.write8(self.base + off, v)
    }

    fn cr_set(&self, bits: u8) {
        self.wr(I2CR, self.rd(I2CR) | bits);
    }

    fn cr_clear(&self, bits: u8) {
        self.wr(I2CR, self.rd(I2CR) & !bits);
    }

    /// Init (rule 4): the block disabled, IFDR from `clock_hz` and
    /// `speed_hz`, the status cleared, the block enabled as a slave (idle).
    /// Returns the divider used.
    pub fn init(&self, clock_hz: u32, speed_hz: u32) -> Result<Divider, i32> {
        let d = divider(clock_hz, speed_hz)?;
        self.wr(I2CR, 0);
        self.wr(IFDR, d.ic);
        self.wr(I2SR, 0);
        self.wr(I2CR, I2CR_IEN);
        Ok(d)
    }

    /// The block reset of rule 6: IEN cleared and set again, which drops
    /// master mode and the transfer state.
    fn reset_block(&self) {
        self.wr(I2CR, 0);
        self.wr(I2SR, 0);
        self.wr(I2CR, I2CR_IEN);
    }

    /// Bus recovery (see the module doc). Returns `-EBUSY` when the bus is
    /// still busy after the block reset.
    pub fn recover(&self) -> Result<(), i32> {
        self.reset_block();
        if self.rd(I2SR) & I2SR_IBB != 0 {
            return Err(-errno::EBUSY);
        }
        Ok(())
    }

    /// Poll I2SR until `(sr & mask != 0) == set`. An arbitration loss ends
    /// the wait with `-EAGAIN`.
    fn wait(&self, mask: u8, set: bool) -> Result<u8, i32> {
        for _ in 0..self.poll_limit {
            let sr = self.rd(I2SR);
            if sr & I2SR_IAL != 0 {
                return Err(-errno::EAGAIN);
            }
            if (sr & mask != 0) == set {
                return Ok(sr);
            }
        }
        Err(-errno::ETIMEDOUT)
    }

    /// Wait for the end of a byte (rule 6) and clear IIF. Returns I2SR as it
    /// was read.
    fn wait_byte(&self) -> Result<u8, i32> {
        for _ in 0..self.poll_limit {
            let sr = self.rd(I2SR);
            if sr & I2SR_IIF != 0 {
                // Write 0 to IIF only: a 1 written to IAL leaves it as it is
                // (rule 3).
                self.wr(I2SR, sr & !I2SR_IIF);
                if sr & I2SR_IAL != 0 {
                    return Err(-errno::EAGAIN);
                }
                return Ok(sr);
            }
            if sr & I2SR_IAL != 0 {
                return Err(-errno::EAGAIN);
            }
        }
        Err(-errno::ETIMEDOUT)
    }

    /// End a failed transfer: a STOP if still master, then a block reset
    /// after an arbitration loss or a timeout. Returns `e`.
    fn fail(&self, e: i32) -> i32 {
        if self.rd(I2CR) & I2CR_MSTA != 0 {
            self.cr_clear(I2CR_MSTA | I2CR_MTX | I2CR_TXAK);
            let _ = self.wait(I2SR_IBB, false);
        }
        if e == -errno::EAGAIN || e == -errno::ETIMEDOUT {
            self.reset_block();
        }
        e
    }

    fn send_address(&self, addr: u8, read: bool) -> Result<(), i32> {
        self.wr(I2DR, (addr << 1) | u8::from(read));
        let sr = self.wait_byte()?;
        if sr & I2SR_RXAK != 0 {
            return Err(-errno::ENODEV);
        }
        Ok(())
    }

    /// START and the address byte (rule 5).
    fn start(&self, addr: u8, read: bool) -> Result<(), i32> {
        if addr > 0x7f {
            return Err(-errno::EINVAL);
        }
        if self.rd(I2SR) & I2SR_IBB != 0 {
            return Err(-errno::EBUSY);
        }
        self.wr(I2SR, 0);
        self.cr_set(I2CR_MSTA | I2CR_MTX);
        self.wait(I2SR_IBB, true)?;
        self.send_address(addr, read)
    }

    /// Repeated START and the address byte (rule 5).
    fn restart(&self, addr: u8, read: bool) -> Result<(), i32> {
        self.cr_set(I2CR_RSTA | I2CR_MTX);
        self.send_address(addr, read)
    }

    /// STOP (rule 5).
    fn stop(&self) -> Result<(), i32> {
        self.cr_clear(I2CR_MSTA | I2CR_MTX | I2CR_TXAK);
        self.wait(I2SR_IBB, false).map(|_| ())
    }

    fn write_bytes(&self, data: &[u8]) -> Result<(), i32> {
        for &b in data {
            self.wr(I2DR, b);
            let sr = self.wait_byte()?;
            if sr & I2SR_RXAK != 0 {
                return Err(-errno::EIO);
            }
        }
        Ok(())
    }

    /// Receive after a read address, ending with the STOP (rule 7).
    fn read_bytes(&self, buf: &mut [u8]) -> Result<(), i32> {
        let n = buf.len();
        self.cr_clear(I2CR_MTX | I2CR_TXAK);
        if n == 1 {
            self.cr_set(I2CR_TXAK);
        }
        let _ = self.rd(I2DR);
        for (i, out) in buf.iter_mut().enumerate() {
            self.wait_byte()?;
            if i + 1 == n {
                self.stop()?;
            } else if i + 2 == n {
                self.cr_set(I2CR_TXAK);
            }
            *out = self.rd(I2DR);
        }
        Ok(())
    }

    /// One write message: START, address, `data`, STOP. An empty `data`
    /// probes the address.
    pub fn write(&self, addr: u8, data: &[u8]) -> Result<(), i32> {
        let r = self.start(addr, false).and_then(|()| self.write_bytes(data)).and_then(|()| self.stop());
        r.map_err(|e| self.fail(e))
    }

    /// One read message: START, address with R, `buf.len()` bytes, STOP.
    pub fn read(&self, addr: u8, buf: &mut [u8]) -> Result<(), i32> {
        if buf.is_empty() {
            return Err(-errno::EINVAL);
        }
        let r = self.start(addr, true).and_then(|()| self.read_bytes(buf));
        r.map_err(|e| self.fail(e))
    }

    /// `wr` then, after a repeated START, `rd` into the buffer, one STOP at
    /// the end. An empty `wr` is a plain read and an empty `rd` a plain
    /// write.
    pub fn write_read(&self, addr: u8, wr: &[u8], rd: &mut [u8]) -> Result<(), i32> {
        if rd.is_empty() {
            return self.write(addr, wr);
        }
        if wr.is_empty() {
            return self.read(addr, rd);
        }
        let r = self
            .start(addr, false)
            .and_then(|()| self.write_bytes(wr))
            .and_then(|()| self.restart(addr, true))
            .and_then(|()| self.read_bytes(rd));
        r.map_err(|e| self.fail(e))
    }
}

/// The I2C addresses of `ip::adv7535`'s bus indexes on the i.MX 8M Nano EVK:
/// main map 0x3d (the EVK's `adv7535@3d`), the DSI/CEC map where NXP's
/// devicetree puts it (`adi,addr-cec = <0x3b>`, the address
/// `adv7535::Config::as_wired` programs), EDID map and packet map at the
/// bridge's defaults.
pub const ADV7535_ADDRS: [u8; 4] =
    [0x3d, adv7535::CEC_ADDR_IMX8MN_EVK, adv7535::EDID_ADDR_DEFAULT, adv7535::PACKET_ADDR_DEFAULT];

/// The I2C address of an `ip::adv7535` bus index, or `-EINVAL` for an
/// index that does not exist.
pub fn adv7535_addr(bus: u32) -> Result<u8, i32> {
    let i = match bus {
        adv7535::BUS_MAIN => 0,
        adv7535::BUS_DSI_CEC => 1,
        adv7535::BUS_EDID => 2,
        adv7535::BUS_PACKET => 3,
        _ => return Err(-errno::EINVAL),
    };
    Ok(ADV7535_ADDRS[i])
}

/// `ip::adv7535`'s bus over one i.MX I2C controller. Delays, logging and
/// GPIO go to `os`, and the transfers go to `i2c` at [`adv7535_addr`].
pub struct Adv7535Bus<'a, M: Mmio, E: Env> {
    pub i2c: ImxI2c<'a, M>,
    pub os: &'a E,
}

impl<M: Mmio, E: Env> Env for Adv7535Bus<'_, M, E> {
    fn busy_wait_us(&self, us: u32) {
        self.os.busy_wait_us(us)
    }
    fn sleep_ms(&self, ms: u32) {
        self.os.sleep_ms(ms)
    }
    fn log_str(&self, level: Level, line: &str) {
        self.os.log_str(level, line)
    }
    fn i2c_write(&self, bus: u32, buf: &[u8]) -> Result<(), i32> {
        self.i2c.write(adv7535_addr(bus)?, buf)
    }
    fn i2c_write_read(&self, bus: u32, wbuf: &[u8], rbuf: &mut [u8]) -> Result<(), i32> {
        self.i2c.write_read(adv7535_addr(bus)?, wbuf, rbuf)
    }
    fn gpio_set(&self, line: u32, value: bool) -> Result<(), i32> {
        self.os.gpio_set(line, value)
    }
}

#[cfg(test)]
mod tests;
