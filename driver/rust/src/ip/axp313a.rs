// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The X-Powers AXP313A PMIC: which registers say whether DCDC1 is on and at
//! what voltage. Registers are read here and never written: the PMIC supplies
//! the whole board.
//!
//! Facts from Linux v6.18 and U-Boot v2026.10 (GPL-2.0: facts and file:line
//! only, nothing transcribed):
//!
//! 1. DCDC1's setting is register 0x13, the on bits of all are 0x10, DCDC1's
//!    bit 0 (linux:include/linux/mfd/axp20x.h:108-109,
//!    linux:drivers/regulator/axp20x-regulator.c:747-750).
//! 2. The setting is bits 6:0, 107 steps (:136-138): 500 mV + 10 mV n up to
//!    70, 1220 mV + 20 mV (n - 71) up to 87, 1600 mV + 100 mV (n - 88) up to
//!    106 (:726-730).
//! 3. Register 0x03 is the version. U-Boot takes the family for
//!    `v & 0xc8 == 0x48` (uboot:arch/arm/mach-sunxi axp_spl.c:64-66, :189);
//!    TF-A knows 0x4b as the AXP313A.

pub const VERSION: u8 = 0x03;
pub const OUTPUT_CONTROL: u8 = 0x10;
pub const DCDC1_CONTROL: u8 = 0x13;

/// `OUTPUT_CONTROL`: DCDC1 on.
pub const DCDC1_ON: u8 = 1 << 0;

/// Is `version` one of the family with these registers?
pub const fn is_axp313(version: u8) -> bool {
    version & 0xc8 == 0x48
}

/// The millivolts of a `DCDC1_CONTROL` value; `None` past the last step.
pub const fn dcdc1_mv(control: u8) -> Option<u32> {
    let n = (control & 0x7f) as u32;
    match n {
        0..=70 => Some(500 + 10 * n),
        71..=87 => Some(1220 + 20 * (n - 71)),
        88..=106 => Some(1600 + 100 * (n - 88)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_are_the_regulator_drivers() {
        let at = |n| dcdc1_mv(n);
        assert_eq!([at(0), at(40), at(70)], [Some(500), Some(900), Some(1200)]);
        assert_eq!([at(71), at(87), at(88), at(106)], [Some(1220), Some(1540), Some(1600), Some(3400)]);
        assert_eq!([at(107), at(127)], [None, None]);
        /* bit 7 is not of the setting */
        assert_eq!(at(0x80 | 31), Some(810));
        assert!(is_axp313(0x4b) && is_axp313(0x48) && is_axp313(0x4c) && !is_axp313(0x40) && !is_axp313(0));
    }
}
