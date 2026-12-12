// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Adopt or cold: what an i.MX 8M Plus image does with the HDMI path
//! (LCDIF3 -> PVI -> DW-HDMI -> PHY) it finds at boot. The Armadillo-X2
//! image starts two ways: kexec'd out of Linux, which leaves LCDIF3 scanning
//! a frame buffer of its own (adopted: only the layer is re-pointed, as
//! src/display/imx8mp_lcdif_adopt.c does), or by `go` from U-Boot, where
//! nothing may be running and [`super::hdmi_chain::bring_up`] brings the
//! chain up from cold. [`decide`] makes that choice at init from register
//! reads alone (it writes nothing), and a build can force either answer
//! (`CONFIG_YAKOGL_X2_DISPLAY_*`, driver/zephyr/Kconfig).
//!
//! Adopt needs every one of these, read in this order so that no read
//! touches a block that is unpowered or unclocked (IMX8MPRM Rev. 3):
//!
//! 1. HDMIMIX powered (`PGC_PU14 SR[PSR]` clear) and its ADB400 handshake
//!    acknowledged (`PU_PWRHSK`), GPC 5.2.11: what makes its bus usable.
//!    Not the request and status bits [`super::hdmi::hdmimix_is_up`] also
//!    wants clean before its own sequence: how another power driver leaves
//!    those says nothing about the domain being on. The GPC and CCM are
//!    always readable.
//! 2. `HDMI_APB_CLK_ROOT` enabled and `ccm_clk_enable_hdmi` (CCGR95) not off:
//!    every HDMIMIX APB access runs on that clock (Table 5-1, Table 5-2).
//! 3. In the HDMI TX block control (13.11.3.1.4-6): the global APB and bus
//!    clocks, the HDMI NoC clock and LCDIF3's APB and bus clocks enabled; the
//!    NoC reset and LCDIF3's APB and async resets released. Only what LCDIF3
//!    needs to be read and to fetch: a running chain set up by another
//!    driver need not have the rest of [`super::hdmi::CLK0`] / `CLK1` set.
//! 4. LCDIF3 timing frames: its pixel clock enabled in the block control
//!    (`LCDIF_PIX_CLK_EN`), `DISP_PARA[DISP_ON]` and `CTRLDESCL0_5[EN]` set
//!    ([`crate::ip::lcdifv3::is_running`], 13.3.3.1.3, 13.3.3.1.16).
//! 5. A layer [`crate::ip::lcdifv3::read_scanout`] can describe (a known
//!    format, a plausible size and pitch) whose address is a frame buffer:
//!    in DRAM (at or above [`DRAM_BASE`], within the controller's 36 address
//!    bits) and 64-bit aligned (13.3.3.1.14-15). An address of 0 is what a
//!    layer reads after reset; scanning it is what wedged the X2's
//!    interconnect on 2026-10-01 (imx8mp_lcdif_adopt.c).
//!
//! The running layer's size is not a condition: the adopt driver scans a
//! smaller sink from the devicetree's buffer (cropped, docs/notes/
//! x2-lcdif-1080.md) and refuses a larger one, as it does today under kexec.

use super::ccm;
use super::gpc;
use super::hdmi::{self, root, GATE_HDMI};
use super::hdmi_chain::Bases;
use super::regs::hdmi_tx_blk_ctl as blk;
use crate::ip::lcdifv3::{self as lcdif, Scanout};
use crate::mmio::Mmio;

/// The lowest DRAM address (IMX8MPRM Rev. 3, 2.1 memory map: DDR from
/// 0x4000_0000). Below it are the boot ROM, OCRAM and the peripherals.
pub const DRAM_BASE: u64 = 0x4000_0000;

/// LCDIF3's address registers hold 32 + 4 bits (13.3.3.1.14-15).
const ADDR_BITS: u32 = 36;

/// Block control clocks LCDIF3 needs to be read and to fetch (step 3).
pub const LCDIF_CLKS: u32 = blk::rtx_clk_ctl0::GLOBAL_APB_CLK_EN_MASK
    | blk::rtx_clk_ctl0::GLOBAL_B_CLK_EN_MASK
    | blk::rtx_clk_ctl0::NOC_HDMI_CLK_EN_MASK
    | blk::rtx_clk_ctl0::LCDIF_APB_CLK_EN_MASK
    | blk::rtx_clk_ctl0::LCDIF_B_CLK_EN_MASK;

/// Block control resets (active low) LCDIF3 needs released (step 3).
pub const LCDIF_RESETS: u32 = blk::rtx_reset_ctl0::NOC_RESET_N_MASK
    | blk::rtx_reset_ctl0::LCDIF_ASYNC_RESET_N_MASK
    | blk::rtx_reset_ctl0::LCDIF_APB_RESET_N_MASK;

/// The build's choice (`CONFIG_YAKOGL_X2_DISPLAY_AUTO` / `_ADOPT` / `_COLD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Adopt what runs, else cold (the default).
    Auto,
    /// Always the adopt driver (it refuses a dark LCDIF3, as before).
    Adopt,
    /// Always the cold bring-up (it stops a running chain first).
    Cold,
}

/// Why the answer is what it is. The numbers are the C side's
/// `YD_IMX8MP_HDMI_BOOT_*` (include/yakogl_drivers.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Why {
    /// Auto, adopt: LCDIF3 scans a frame buffer (all five conditions).
    Running = 0,
    /// The build forced the answer; nothing was required.
    Forced = 1,
    /// Auto, cold: HDMIMIX is not powered (condition 1).
    HdmimixOff = 2,
    /// Auto, cold: HDMI_APB_CLK_ROOT or CCGR95 off (condition 2).
    ApbClockOff = 3,
    /// Auto, cold: LCDIF3's block control clocks or resets (condition 3).
    LcdifGated = 4,
    /// Auto, cold: LCDIF3 is not timing frames (condition 4).
    LcdifStopped = 5,
    /// Auto, cold: the layer is not a frame buffer (condition 5).
    NoFrameBuffer = 6,
}

/// The answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub adopt: bool,
    pub why: Why,
    /// What LCDIF3 scans, when it could be read and describes a layer
    /// (also for a forced answer, as far as the reads were safe).
    pub found: Option<Scanout>,
}

/// The address is one a frame buffer can have (condition 5).
pub fn is_frame_buffer(phys: u64) -> bool {
    phys >= DRAM_BASE && phys >> ADDR_BITS == 0 && phys.is_multiple_of(8)
}

/// Condition 1: HDMIMIX is on and its bus answers.
pub fn hdmimix_powered(m: &impl Mmio, gpc_base: usize) -> bool {
    let s = gpc::state(m, gpc_base, &hdmi::HDMIMIX);
    !s.psr && s.adb_ack
}

/// Read the path's state (conditions 1-5, in order; reads only).
/// `Ok` is a layer to adopt; `Err` says which condition failed and carries
/// the layer when one could be read.
pub fn probe(m: &impl Mmio, b: &Bases) -> Result<Scanout, (Why, Option<Scanout>)> {
    if !hdmimix_powered(m, b.gpc) {
        return Err((Why::HdmimixOff, None));
    }
    if !ccm::root_setting(m, b.ccm, root::HDMI_APB).enabled || !ccm::gate_runs(m, b.ccm, GATE_HDMI) {
        return Err((Why::ApbClockOff, None));
    }
    let clk0 = m.read32(b.blk + blk::RTX_CLK_CTL0 as usize);
    let rst = m.read32(b.blk + blk::RTX_RESET_CTL0 as usize);
    if clk0 & LCDIF_CLKS != LCDIF_CLKS || rst & LCDIF_RESETS != LCDIF_RESETS {
        return Err((Why::LcdifGated, None));
    }
    if clk0 & blk::rtx_clk_ctl0::LCDIF_PIX_CLK_EN_MASK == 0 || !lcdif::is_running(m, b.lcdif) {
        return Err((Why::LcdifStopped, None));
    }
    match lcdif::read_scanout(m, b.lcdif) {
        Some(s) if is_frame_buffer(s.phys) => Ok(s),
        s => Err((Why::NoFrameBuffer, s)),
    }
}

/// Adopt or cold (see the module text). Writes nothing; a forced cold
/// answer reads nothing either.
pub fn decide(m: &impl Mmio, b: &Bases, choice: Choice) -> Decision {
    match choice {
        Choice::Cold => Decision { adopt: false, why: Why::Forced, found: None },
        Choice::Adopt => {
            let found = match probe(m, b) {
                Ok(s) => Some(s),
                Err((_, s)) => s,
            };
            Decision { adopt: true, why: Why::Forced, found }
        }
        Choice::Auto => match probe(m, b) {
            Ok(s) => Decision { adopt: true, why: Why::Running, found: Some(s) },
            Err((why, found)) => Decision { adopt: false, why, found },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ip::lcdifv3::Layer;
    use crate::model::TestEnv;
    use crate::model_hdmi::{Access, HdmiModel, BLK, CCM, GPC, HDMI, LCDIF, PHY, PVI};
    use crate::soc::imx8mp::hdmi_chain::{self as chain, Config, TestPicture};
    use crate::soc::imx8mp::regs::{ccm as ccmr, lcdif as lr};
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    const FB: u64 = 0x9000_0000;

    fn bases(m: &HdmiModel) -> Bases {
        Bases {
            lcdif: m.base(LCDIF),
            hdmi: m.base(HDMI),
            phy: m.base(PHY),
            blk: m.base(BLK),
            pvi: m.base(PVI),
            gpc: m.base(GPC),
            ccm: m.base(CCM),
        }
    }

    /// The X2's devicetree mode (armadillo_x2_mimx8ml8_a53.dts).
    fn x2() -> Config {
        Config {
            mode: crate::video::WUXGA_60_RB,
            max_ppm: 5000,
            clock_sel: hdmi::ClockSel { htx_pipe: None, htxphy: None, lcdif: None },
            phy_if: crate::ip::dw_hdmi_tx::PhyIf { conf0: None, phyrstz: None },
            lcdif_pxck_rising: false,
            desc3_extra: 0,
            noc_hurry: 7,
            panic: Some(lcdif::Panic { low: 170, high: 340 }),
            power_cycle: true,
            stop_after: 0,
            test: TestPicture::None,
            phy_regs: None,
            blk_extra: super::hdmi::BlkExtra { clk0: 0, clk1: 0, resets: 0 },
        }
    }

    /// The path as a previous owner leaves it scanning `FB`: the model after
    /// a whole bring-up (what Linux leaves under kexec, as far as the
    /// conditions go; the Linux dump is the board's word on it).
    fn running() -> HdmiModel {
        let m = HdmiModel::new();
        let b = bases(&m);
        chain::bring_up(&m, &b, &TestEnv::default(), &x2(), &Layer { phys: FB, pitch: 0, desc3_extra: 0 }).unwrap();
        m
    }

    /// Decide on `m` and check that deciding wrote nothing.
    fn decide_ro(m: &HdmiModel, c: Choice) -> Decision {
        let before = m.accesses().len();
        let d = decide(m, &bases(m), c);
        let writes = m.accesses()[before..].iter().filter(|a| matches!(a, Access::W(..))).count();
        assert_eq!(writes, 0, "deciding wrote to the hardware");
        d
    }

    fn reads_of(m: &HdmiModel, from: usize, block: &str) -> usize {
        m.accesses()[from..].iter().filter(|a| matches!(a, Access::R(b, ..) if *b == block)).count()
    }

    #[test]
    fn reset_values_go_cold_without_touching_hdmimix() {
        // Power-on reset: both domains off (the model's start). The model
        // fails the test on any block-control or LCDIF read here.
        let m = HdmiModel::new();
        let d = decide_ro(&m, Choice::Auto);
        assert_eq!(d, Decision { adopt: false, why: Why::HdmimixOff, found: None });
        assert_eq!(reads_of(&m, 0, BLK) + reads_of(&m, 0, LCDIF), 0);
    }

    #[test]
    fn a_running_chain_is_adopted() {
        let m = running();
        let d = decide_ro(&m, Choice::Auto);
        assert!(d.adopt);
        assert_eq!(d.why, Why::Running);
        let s = d.found.unwrap();
        assert_eq!((s.width, s.height, s.pitch, s.bytes_pp, s.phys), (1920, 1200, 7680, 4, FB));
    }

    #[test]
    fn a_running_chain_with_only_lcdif3s_clocks_is_adopted() {
        // Another driver need not open what this one's bring-up opens: clear
        // every block-control clock the conditions do not name.
        let m = running();
        let c0 = m.peek(BLK, blk::RTX_CLK_CTL0);
        m.poke(BLK, blk::RTX_CLK_CTL0, c0 & (LCDIF_CLKS | blk::rtx_clk_ctl0::LCDIF_PIX_CLK_EN_MASK));
        let d = decide_ro(&m, Choice::Auto);
        assert_eq!((d.adopt, d.why), (true, Why::Running));
    }

    #[test]
    fn power_request_status_bits_do_not_decide() {
        // A previous owner's power driver may leave a request or status bit
        // that the cold sequence wants clean; the domain is still on.
        use crate::soc::imx8mp::regs::gpc as g;
        let m = running();
        m.poke(GPC, g::a53_pu_pgc_pup_status(0), hdmi::HDMIMIX.trigger);
        assert!(!hdmi::hdmimix_is_up(&m, m.base(GPC)));
        let d = decide_ro(&m, Choice::Auto);
        assert_eq!((d.adopt, d.why), (true, Why::Running));
    }

    #[test]
    fn hdmimix_without_its_adb400_acknowledge_goes_cold() {
        use crate::soc::imx8mp::regs::gpc as g;
        let m = running();
        m.poke(GPC, g::PU_PWRHSK, 0);
        let from = m.accesses().len();
        let d = decide_ro(&m, Choice::Auto);
        assert_eq!((d.adopt, d.why), (false, Why::HdmimixOff));
        assert_eq!(reads_of(&m, from, BLK) + reads_of(&m, from, LCDIF), 0);
    }

    #[test]
    fn a_smaller_running_mode_is_still_adopted() {
        // 1920x1080 from a capture sink inside the 1920x1200 buffer: the adopt
        // driver crops it (docs/notes/x2-lcdif-1080.md), as under kexec today.
        let m = running();
        m.poke(LCDIF, lr::CTRLDESCL0_1, 1080 << 16 | 1920);
        let d = decide_ro(&m, Choice::Auto);
        assert!(d.adopt);
        assert_eq!(d.found.map(|s| (s.width, s.height)), Some((1920, 1080)));
    }

    #[test]
    fn hdmimix_powered_down_again_goes_cold() {
        let m = running();
        chain::shut_down(&m, &bases(&m), &TestEnv::default()).unwrap();
        let from = m.accesses().len();
        let d = decide_ro(&m, Choice::Auto);
        assert_eq!((d.adopt, d.why), (false, Why::HdmimixOff));
        assert_eq!(reads_of(&m, from, BLK) + reads_of(&m, from, LCDIF), 0);
    }

    #[test]
    fn an_apb_clock_off_goes_cold_before_the_block_control_is_read() {
        for (off, val) in [(ccmr::target_root(root::HDMI_APB), 0u32), (ccmr::ccgr(GATE_HDMI), 0)] {
            let m = running();
            m.poke(CCM, off, val);
            let from = m.accesses().len();
            let d = decide_ro(&m, Choice::Auto);
            assert_eq!((d.adopt, d.why), (false, Why::ApbClockOff), "CCM {off:#x}");
            assert_eq!(reads_of(&m, from, BLK) + reads_of(&m, from, LCDIF), 0);
        }
    }

    #[test]
    fn lcdif3_gated_or_in_reset_goes_cold_without_reading_it() {
        let cases = [
            (blk::RTX_CLK_CTL0, blk::rtx_clk_ctl0::LCDIF_APB_CLK_EN_MASK),
            (blk::RTX_CLK_CTL0, blk::rtx_clk_ctl0::LCDIF_B_CLK_EN_MASK),
            (blk::RTX_CLK_CTL0, blk::rtx_clk_ctl0::GLOBAL_APB_CLK_EN_MASK),
            (blk::RTX_RESET_CTL0, blk::rtx_reset_ctl0::LCDIF_APB_RESET_N_MASK),
            (blk::RTX_RESET_CTL0, blk::rtx_reset_ctl0::LCDIF_ASYNC_RESET_N_MASK),
        ];
        for (reg, bit) in cases {
            let m = running();
            m.poke(BLK, reg, m.peek(BLK, reg) & !bit);
            let from = m.accesses().len();
            let d = decide_ro(&m, Choice::Auto);
            assert_eq!((d.adopt, d.why), (false, Why::LcdifGated), "{reg:#x} {bit:#x}");
            assert_eq!(reads_of(&m, from, LCDIF), 0);
        }
    }

    #[test]
    fn lcdif3_not_timing_frames_goes_cold() {
        let m = running();
        m.poke(BLK, blk::RTX_CLK_CTL0, m.peek(BLK, blk::RTX_CLK_CTL0) & !blk::rtx_clk_ctl0::LCDIF_PIX_CLK_EN_MASK);
        assert_eq!(decide_ro(&m, Choice::Auto).why, Why::LcdifStopped);

        let m = running();
        m.poke(LCDIF, lr::CTRLDESCL0_5, m.peek(LCDIF, lr::CTRLDESCL0_5) & !lr::ctrldescl0_5::EN_MASK);
        assert_eq!(decide_ro(&m, Choice::Auto).why, Why::LcdifStopped);

        let m = running();
        m.poke(LCDIF, lr::DISP_PARA, m.peek(LCDIF, lr::DISP_PARA) & !lr::disp_para::DISP_ON_MASK);
        let d = decide_ro(&m, Choice::Auto);
        assert_eq!((d.adopt, d.why), (false, Why::LcdifStopped));
    }

    #[test]
    fn a_layer_that_is_no_frame_buffer_goes_cold() {
        // 0 (a layer after reset), the boot ROM, OCRAM, the GPU's registers,
        // unaligned
        for (hi, lo) in [(0, 0), (0, 0x0010_0000), (0, 0x0090_0000), (0, 0x3800_0000), (0, 0x9000_0004)] {
            let m = running();
            m.poke(LCDIF, lr::CTRLDESCL_LOW0_4, lo);
            m.poke(LCDIF, lr::CTRLDESCL_HIGH0_4, hi);
            let d = decide_ro(&m, Choice::Auto);
            assert_eq!((d.adopt, d.why), (false, Why::NoFrameBuffer), "{hi:#x}:{lo:#x}");
            assert_eq!(d.found.map(|s| s.phys), Some(u64::from(hi) << 32 | u64::from(lo)));
        }
        // a format the controller does not describe as a layer
        let m = running();
        let d5 = m.peek(LCDIF, lr::CTRLDESCL0_5);
        m.poke(LCDIF, lr::CTRLDESCL0_5, d5 & !lr::ctrldescl0_5::BPP_MASK);
        let d = decide_ro(&m, Choice::Auto);
        assert_eq!((d.adopt, d.why, d.found), (false, Why::NoFrameBuffer, None));
    }

    #[test]
    fn high_dram_is_a_frame_buffer() {
        assert!(is_frame_buffer(DRAM_BASE));
        assert!(is_frame_buffer(0x1_2000_0000));
        assert!(!is_frame_buffer(DRAM_BASE - 8));
        assert!(!is_frame_buffer(1 << 36));
    }

    #[test]
    fn forced_cold_reads_nothing() {
        let m = running();
        let from = m.accesses().len();
        let d = decide_ro(&m, Choice::Cold);
        assert_eq!(d, Decision { adopt: false, why: Why::Forced, found: None });
        assert_eq!(m.accesses().len(), from);
    }

    #[test]
    fn forced_adopt_reports_what_it_found() {
        let m = running();
        let d = decide_ro(&m, Choice::Adopt);
        assert_eq!((d.adopt, d.why), (true, Why::Forced));
        assert_eq!(d.found.map(|s| s.phys), Some(FB));

        let m = HdmiModel::new();
        let d = decide_ro(&m, Choice::Adopt);
        assert_eq!(d, Decision { adopt: true, why: Why::Forced, found: None });
    }

    // ---- the board's registers --------------------------------------------

    /// Registers read from a board: reads of an address the snapshot lacks
    /// are recorded (and read 0); writes fail the test.
    struct Snapshot {
        regs: BTreeMap<usize, u32>,
        missing: RefCell<Vec<usize>>,
    }

    impl Mmio for Snapshot {
        fn read32(&self, addr: usize) -> u32 {
            self.regs.get(&addr).copied().unwrap_or_else(|| {
                self.missing.borrow_mut().push(addr);
                0
            })
        }
        fn write32(&self, addr: usize, val: u32) {
            panic!("deciding wrote {val:#x} to {addr:#x}");
        }
        fn read8(&self, addr: usize) -> u8 {
            self.read32(addr) as u8
        }
        fn write8(&self, addr: usize, val: u8) {
            self.write32(addr, u32::from(val))
        }
    }

    /// The physical bases (IMX8MPRM Rev. 3 memory map), as in the X2's
    /// devicetree node.
    const REAL: Bases = Bases {
        lcdif: 0x32fc_6000,
        hdmi: 0x32fd_8000,
        phy: 0x32fd_ff00,
        blk: 0x32fc_0000,
        pvi: 0x32fc_4000,
        gpc: 0x303a_0000,
        ccm: 0x3038_0000,
    };

    const LINUX_DUMP: &str = include_str!("../../../../docs/x2-hdmi-dump-linux.txt");

    fn snapshot(text: &str) -> Snapshot {
        let regs = text
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim())
            .filter(|l| !l.is_empty())
            .map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                assert_eq!(f.len(), 3, "dump line {l:?}");
                let hex = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).expect("hex");
                (hex(f[0]) as usize, hex(f[2]) as u32)
            })
            .collect();
        Snapshot { regs, missing: RefCell::new(Vec::new()) }
    }

    #[test]
    fn the_linux_dump_is_adopted() {
        // driver/docs/x2-hdmi-dump-linux.txt: the X2's registers while its
        // Linux shows a picture, i.e. what a kexec'd image finds. Until it is
        // taken (driver/docs/x2-hdmi-cold.md, board plan (a)) the model's
        // running chain above stands in for it.
        let s = snapshot(LINUX_DUMP);
        if s.regs.is_empty() {
            return;
        }
        let d = decide(&s, &REAL, Choice::Auto);
        let missing = s.missing.borrow();
        assert!(
            missing.is_empty(),
            "the dump lacks registers the decision reads (add them to the read list): {:#x?}",
            *missing
        );
        assert_eq!((d.adopt, d.why), (true, Why::Running), "the Linux dump decides {d:?}");
    }

    #[test]
    fn a_snapshot_of_reset_values_goes_cold() {
        // The GPC as a power-on reset leaves it (5.2.11: no PU domain
        // mapped or requested, every PGC's PSR set, no ADB400 handshake):
        // only GPC registers may be read.
        use crate::soc::imx8mp::regs::{gpc as g, gpc_pgc as p};
        let mut regs = BTreeMap::new();
        for off in [g::PGC_CPU_A53_MAPPING, g::PU_PGC_SW_PUP_REQ, g::PU_PWRHSK] {
            regs.insert(REAL.gpc + off as usize, 0);
        }
        for n in 0..3 {
            regs.insert(REAL.gpc + g::a53_pu_pgc_pup_status(n) as usize, 0);
        }
        for pgc in [hdmi::HDMIMIX.pgc, hdmi::HDMI_PHY.pgc] {
            regs.insert(REAL.gpc + p::pu_ctrl(pgc) as usize, 0);
            regs.insert(REAL.gpc + p::pu_sr(pgc) as usize, p::pu_sr::PSR_MASK);
        }
        let s = Snapshot { regs, missing: RefCell::new(Vec::new()) };
        let d = decide(&s, &REAL, Choice::Auto);
        assert_eq!(d, Decision { adopt: false, why: Why::HdmimixOff, found: None });
        assert!(s.missing.borrow().is_empty(), "read outside the GPC: {:#x?}", s.missing.borrow());
    }
}
