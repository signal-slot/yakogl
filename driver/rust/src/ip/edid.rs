// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The detailed timings of an EDID's 128-byte base block, as the
//! [`VideoMode`] that `samsung_dsim::mode_fit` judges. `no_std`, no
//! allocation. The field decode, the header and checksum test and the
//! preferred mode are `crate::video`'s ([`edid_block_ok`], [`edid_dtd`],
//! [`edid_preferred`]); this module adds the walk over all four descriptor
//! slots of the base block (bytes 54-125, VESA E-EDID 1.4 section 3.10.2)
//! and the verdict ([`fit_preferred`], `mode_fit::fit_edid`). Extension
//! blocks are skipped: only the base block is read.

use crate::errno::EINVAL;
use crate::ip::samsung_dsim::mode_fit::{self, Fit, Rule};
use crate::video::{edid_block_ok, edid_dtd, edid_preferred, VideoMode};

/// The four 18-byte descriptor slots of the base block start here.
const DESC_AT: usize = 54;
const DESC_LEN: usize = 18;
const DESC_COUNT: usize = 4;

/// The base block of `edid`, if it is at least 128 bytes with a good header
/// and checksum. `-EINVAL` otherwise.
fn base_block(edid: &[u8]) -> Result<&[u8; 128], i32> {
    let b: &[u8; 128] = edid.get(..128).and_then(|b| b.try_into().ok()).ok_or(-EINVAL)?;
    if edid_block_ok(b) {
        Ok(b)
    } else {
        Err(-EINVAL)
    }
}

/// Call `f(index, mode)` for each usable detailed timing of the base block,
/// in slot order; `index` is the slot (0-3), and slot 0 is the preferred
/// mode. Display descriptors (zero pixel clock) and timings that
/// [`edid_dtd`] refuses are skipped. `-EINVAL` for a short buffer, a bad
/// header or a bad checksum.
pub fn for_each_dtd<F: FnMut(usize, VideoMode)>(edid: &[u8], mut f: F) -> Result<(), i32> {
    let block = base_block(edid)?;
    for slot in 0..DESC_COUNT {
        let at = DESC_AT + slot * DESC_LEN;
        let dtd: &[u8; DESC_LEN] = block[at..at + DESC_LEN].try_into().map_err(|_| -EINVAL)?;
        if let Some(mode) = edid_dtd(dtd) {
            f(slot, mode);
        }
    }
    Ok(())
}

/// The preferred mode: the first descriptor, which must be a usable timing.
pub fn preferred(edid: &[u8]) -> Result<VideoMode, i32> {
    edid_preferred(edid)
}

/// `mode_fit`'s verdict for the preferred mode on `lanes` DSI lanes with the
/// DSIM PLL on `ref_hz` (the i.MX 8M Nano EVK: 4 lanes,
/// [`mode_fit::IMX8MN_DSIM_REF_HZ`]).
pub fn fit_preferred(edid: &[u8], lanes: u32, ref_hz: u32) -> Result<(VideoMode, Result<Fit, Rule>), i32> {
    mode_fit::fit_edid(edid, lanes, ref_hz)
}

#[cfg(test)]
pub(crate) mod wsd034;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::FHD1080_60;

    const LANES: u32 = 4;
    const REF: u32 = mode_fit::IMX8MN_DSIM_REF_HZ;

    /// What an EDID detailed timing can hold: the vertical front porch is 6
    /// bits (0-63), the vertical sync 6 bits, the horizontal ones 10 bits.
    fn encodable(m: &VideoMode) -> bool {
        m.hfront < 1024 && m.hsync < 1024 && m.vfront < 64 && m.vsync < 64
    }

    /// Encode `m` as a detailed timing descriptor (digital separate sync).
    fn encode(m: &VideoMode) -> [u8; 18] {
        assert!(encodable(m), "{m:?} does not fit a detailed timing descriptor");
        let (hb, vb) = (m.hblank(), m.vblank());
        let mut d = [0u8; 18];
        let clk = m.pixel_clock_hz / 10_000;
        d[0] = clk as u8;
        d[1] = (clk >> 8) as u8;
        d[2] = m.hactive as u8;
        d[3] = hb as u8;
        d[4] = ((m.hactive >> 8) << 4 | hb >> 8) as u8;
        d[5] = m.vactive as u8;
        d[6] = vb as u8;
        d[7] = ((m.vactive >> 8) << 4 | vb >> 8) as u8;
        d[8] = m.hfront as u8;
        d[9] = m.hsync as u8;
        d[10] = ((m.vfront & 0xf) << 4 | m.vsync & 0xf) as u8;
        d[11] = ((m.hfront >> 8) << 6 | (m.hsync >> 8) << 4 | (m.vfront >> 4) << 2 | m.vsync >> 4) as u8;
        d[17] = 0x18 | u8::from(m.hsync_high) << 1 | u8::from(m.vsync_high) << 2;
        d
    }

    /// A base block holding `dtds` from slot 0, header and checksum valid.
    fn block(dtds: &[VideoMode]) -> [u8; 128] {
        let mut b = [0u8; 128];
        b[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        for (i, m) in dtds.iter().enumerate() {
            let at = DESC_AT + i * DESC_LEN;
            b[at..at + DESC_LEN].copy_from_slice(&encode(m));
        }
        let sum = b.iter().fold(0u8, |a, &x| a.wrapping_add(x));
        b[127] = sum.wrapping_neg();
        b
    }

    #[test]
    fn nanokvm_1080p_template_mode() {
        let e = block(&[FHD1080_60]);
        assert_eq!(preferred(&e), Ok(FHD1080_60));
        let (m, v) = fit_preferred(&e, LANES, REF).unwrap();
        assert_eq!((m.hactive, m.vactive, m.pixel_clock_hz), (1920, 1080, 148_500_000));
        assert!(v.is_ok());
    }

    /// The panel's own EDID: exactly one mode in the base block, its 60 Hz
    /// total, and `mode_fit` accepts it on four lanes.
    #[test]
    fn the_wsd034_panel_edid_gives_800x800_at_60_hz() {
        assert_eq!(preferred(&wsd034::EDID), Ok(wsd034::MODE));
        let m = wsd034::MODE;
        assert_eq!((m.htotal(), m.vtotal(), m.refresh_mhz(m.pixel_clock_hz)), (1100, 900, 60_000));
        let mut seen = [None; 4];
        for_each_dtd(&wsd034::EDID, |i, m| seen[i] = Some(m)).unwrap();
        assert_eq!(seen, [Some(wsd034::MODE), None, None, None]);
        let (_, v) = fit_preferred(&wsd034::EDID, LANES, REF).unwrap();
        assert_eq!(v.unwrap().lane_rate_hz, 356_400_000);
        // the extension block is whole too
        assert!(edid_block_ok(wsd034::EDID[..128].try_into().unwrap()));
        assert_eq!(wsd034::EDID[128..].iter().fold(0u8, |a, &x| a.wrapping_add(x)), 0);
        // and the encoder of these tests writes the same descriptor (the
        // panel leaves the image size and border fields zero)
        assert_eq!(encode(&m), wsd034::EDID[DESC_AT..DESC_AT + DESC_LEN]);
    }

    #[test]
    fn every_slot_is_walked_and_descriptors_skipped() {
        // slot 1 is left as a display descriptor (zero clock)
        let mut e = block(&[FHD1080_60]);
        let at = DESC_AT + 2 * DESC_LEN;
        e[at..at + DESC_LEN].copy_from_slice(&encode(&wsd034::MODE));
        e[127] = 0;
        let sum = e.iter().fold(0u8, |a, &x| a.wrapping_add(x));
        e[127] = sum.wrapping_neg();
        let mut seen = [None; 4];
        for_each_dtd(&e, |i, m| seen[i] = Some(m)).unwrap();
        assert_eq!(seen, [Some(FHD1080_60), None, Some(wsd034::MODE), None]);
    }

    #[test]
    fn bad_blocks_are_refused() {
        let good = block(&[wsd034::MODE]);
        assert_eq!(for_each_dtd(&good[..127], |_, _| ()), Err(-EINVAL));
        let mut bad_sum = good;
        bad_sum[127] ^= 1;
        assert_eq!(preferred(&bad_sum), Err(-EINVAL));
        assert_eq!(for_each_dtd(&bad_sum, |_, _| ()), Err(-EINVAL));
        let mut bad_hdr = good;
        bad_hdr[0] = 1;
        bad_hdr[127] = bad_hdr[127].wrapping_sub(1);
        assert_eq!(preferred(&bad_hdr), Err(-EINVAL));
        // slot 0 is not a timing: no preferred mode
        assert_eq!(preferred(&block(&[])), Err(-EINVAL));
        assert!(fit_preferred(&block(&[]), LANES, REF).is_err());
        // an extension block after a good base block is skipped
        let mut with_ext = [0u8; 256];
        with_ext[..128].copy_from_slice(&good);
        assert_eq!(preferred(&with_ext), Ok(wsd034::MODE));
    }
}
