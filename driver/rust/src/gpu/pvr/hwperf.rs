// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A reader for the firmware's HWPerf packet stream (docs/notes/pvr-hwperf.md,
//! "(b) Events, packet layout, clock" and "(d) Diff sketch").
//!
//! The firmware, with HWPerf on, writes one packet per event into a buffer the
//! host reads: when a TA or 3D task started and finished on the hardware, when
//! its background task (the CCB processing) and its IRQ task ran, when it
//! checked and updated a kick's fences. The stamps are the firmware's own, so
//! they split the time between a post and a fence that the host's reads
//! cannot (docs/notes/pvr-fence-wait.md, docs/notes/am62p-slow-terrain.md).
//!
//! A pure decoder over a byte slice ([`Reader`]), a per-kick summary
//! ([`summarize`]) and the drain of the firmware's buffer ([`drain`],
//! [`drain_log`], `yd_pvr_hwperf_drain`). The firmware init turns HWPerf on
//! with `fwinit::FWINIT_HWPERF` (Kconfig `CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF`,
//! off by default): the buffer, its size and [`PROBE_FILTER`]. Without it the
//! drain finds a size of 0 and reads nothing. There is no allocator: the
//! reader borrows the slice and the summary writes into a slice the caller
//! gives.
//!
//! Layout. Every number here comes from the vendored DDK 25.2 headers
//! (`third_party/ti-img-rogue-ddk-25.2`, `UPSTREAM`: rogueddk 25.2@6850647),
//! the ones our firmware was built from. Paths below are relative to its
//! `include/` directory. The packets are little-endian (the firmware's and the
//! host's byte order).
//!
//! Clock. The firmware stamps with `RGX_CR_TIMER`, "it increments by 1 every
//! 256 GPU clock ticks" (`rogue/rgx_fwif_km.h:1898-1901`). Whether the
//! firmware writes that raw value into `ui64Timestamp` or a converted one is
//! not in the headers (the note's (b), "\[knowledge\]"); the reader keeps the
//! stamp as it is, in ticks, and [`ticks_to_ns`] converts a difference at a
//! given core clock.

use super::fwif::{
    rd32, wr32, FW_CONFIG_HEAP_ALLOC_GRANULARITY, FW_HEAP_SIZE, HWPERFDATA_DROP_COUNT, HWPERFDATA_RIDX,
    HWPERFDATA_SIZE, HWPERFDATA_SIZE_FIELD, HWPERFDATA_WIDX, HWPERFDATA_WRAP_COUNT, OSINIT_HWPERF_DATA,
    OSINIT_HWPERF_RUNTIME_CFG, RUNTIME_HWPERFCFG_BUF,
};
use super::km::YdPvrKm;

/// Signatures of a valid packet, `ui32Sig`: 'HWP2', 'HWPA', 'HWPB', 'HWPC'
/// (`rgx_hwperf_common.h:270`, `:274`, `:278`, `:282`;
/// `HWPERF_PACKET_ISVALID`, `:284-288`).
pub const SIG_V2: u32 = 0x4857_5032;
pub const SIG_V2A: u32 = 0x4857_5041;
pub const SIG_V2B: u32 = 0x4857_5042;
pub const SIG_V2C: u32 = 0x4857_5043;

/// `sizeof(RGX_HWPERF_V2_PACKET_HDR)`: four `u32` and a `u64`
/// (`rgx_hwperf_common.h:295-301`).
pub const HDR_SIZE: usize = 24;
/// `RGX_HWPERF_SIZE_MASK`, the size bits of `ui32Size`
/// (`rgx_hwperf_common.h:308`).
pub const SIZE_MASK: u32 = 0xFFFF;
/// `RGX_HWPERF_MAX_PACKET_SIZE`, 3 KB (`rgx_hwperf_common.h:315`).
pub const MAX_PACKET_SIZE: usize = 0xC00;
/// `PVRSRVTL_PACKET_ALIGNMENT`: every packet size is a multiple of it
/// (`pvrsrv_tlcommon.h:64`; `RGX_HWPERF_MAKE_SIZE_FIXED`,
/// `rgx_hwperf_common.h:326-329`).
pub const PACKET_ALIGN: usize = 8;
/// `RGX_HWPERF_TYPEID_EVENT_MASK`, the event type bits of `eTypeId`
/// (`rgx_hwperf_common.h:356`).
pub const TYPEID_EVENT_MASK: u32 = 0x7FFF;

/// Event types (`RGX_HWPERF_EVENT_TYPE`, `rgx_hwperf_common.h:82-170`): the
/// ones docs/notes/pvr-hwperf.md (b) names.
pub mod ev {
    /// `RGX_HWPERF_FW_BGSTART`, "Background task processing start" (`:89`).
    pub const FW_BGSTART: u32 = 0x01;
    /// `RGX_HWPERF_FW_BGEND` (`:90`).
    pub const FW_BGEND: u32 = 0x02;
    /// `RGX_HWPERF_FW_IRQSTART` (`:91`).
    pub const FW_IRQSTART: u32 = 0x03;
    /// `RGX_HWPERF_FW_IRQEND` (`:93`).
    pub const FW_IRQEND: u32 = 0x04;
    /// `RGX_HWPERF_FW_DBGSTART`, `_DBGEND` (`:94-95`); the FW range ends
    /// at 0x06 (`:97`).
    pub const FW_DBGSTART: u32 = 0x05;
    pub const FW_DBGEND: u32 = 0x06;
    /// `RGX_HWPERF_HW_PMOOM_TAPAUSE` (`:102`).
    pub const HW_PMOOM_TAPAUSE: u32 = 0x07;
    /// `RGX_HWPERF_HW_TAKICK`, `_TAFINISHED` (`:104-105`).
    pub const HW_TAKICK: u32 = 0x08;
    pub const HW_TAFINISHED: u32 = 0x09;
    /// `RGX_HWPERF_HW_3DTQKICK` (`:106`).
    pub const HW_3DTQKICK: u32 = 0x0A;
    /// `RGX_HWPERF_HW_3DKICK`, `_3DFINISHED` (`:107-108`).
    pub const HW_3DKICK: u32 = 0x0B;
    pub const HW_3DFINISHED: u32 = 0x0C;
    /// `RGX_HWPERF_HW_CDMKICK`, `_CDMFINISHED` (`:109-110`).
    pub const HW_CDMKICK: u32 = 0x0D;
    pub const HW_CDMFINISHED: u32 = 0x0E;
    /// `RGX_HWPERF_HW_TLAKICK`, `_TLAFINISHED` (`:111-112`).
    pub const HW_TLAKICK: u32 = 0x0F;
    pub const HW_TLAFINISHED: u32 = 0x10;
    /// `RGX_HWPERF_HW_3DSPMKICK` (`:113`), the partial render's 3D.
    pub const HW_3DSPMKICK: u32 = 0x11;
    /// `RGX_HWPERF_HW_3DTQFINISHED` (`:120`).
    pub const HW_3DTQFINISHED: u32 = 0x17;
    /// `RGX_HWPERF_HW_3DSPMFINISHED` (`:121`).
    pub const HW_3DSPMFINISHED: u32 = 0x18;
    /// `RGX_HWPERF_HW_PMOOM_TARESUME` (`:123-124`); HW range 0 ends here
    /// (`:127`).
    pub const HW_PMOOM_TARESUME: u32 = 0x19;
    /// `RGX_HWPERF_CLKS_CHG`, `_GPU_STATE_CHG` (`:130-131`).
    pub const CLKS_CHG: u32 = 0x1A;
    pub const GPU_STATE_CHG: u32 = 0x1B;
    /// `RGX_HWPERF_PWR_CHG` (`:141`).
    pub const PWR_CHG: u32 = 0x23;
    /// `RGX_HWPERF_HW_TDMKICK`, `_TDMFINISHED` (`:146-147`), HW range 1
    /// (`:144-150`, through `NULLKICK` 0x2A).
    pub const HW_TDMKICK: u32 = 0x28;
    pub const HW_TDMFINISHED: u32 = 0x29;
    pub const HW_NULLKICK: u32 = 0x2A;
    /// `RGX_HWPERF_CSW_START`, `_FINISHED` (`:154-155`).
    pub const CSW_START: u32 = 0x30;
    pub const CSW_FINISHED: u32 = 0x31;
    /// `RGX_HWPERF_UFO`, "FW UFO Check / Update" (`:161`).
    pub const UFO: u32 = 0x38;
    /// `RGX_HWPERF_FWACT` (`:162`).
    pub const FWACT: u32 = 0x39;
    /// `RGX_HWPERF_MAX_TYPE`: types are below it, a filter bit each
    /// (`:170`).
    pub const MAX_TYPE: u32 = 0x40;
}

/// `RGX_HWPERF_EVENT_MASK_VALUE(type)`, the filter bit of an event type
/// (`rogue/rgx_hwperf.h:347`, `1 << type`). For the later firmware init
/// (`RGXFWIF_HWPERFDATA.ui64HWPerfFilter`, docs/notes/pvr-hwperf.md (a)).
pub const fn mask_value(ty: u32) -> u64 {
    1u64 << (ty & (ev::MAX_TYPE - 1))
}

/// Every type from `first` to `last` (the DDK's `MASK_RANGE_IMPL`,
/// `rogue/rgx_hwperf.h:381-386`).
const fn mask_range(first: u32, last: u32) -> u64 {
    ((1u64 << (last - first + 1)) - 1) << first
}

/// The event filter the firmware init writes with `FWINIT_HWPERF`
/// (docs/notes/pvr-hwperf.md (b)): every HW kick and finish
/// (`RGX_HWPERF_EVENT_MASK_HW_KICKFINISH`, the periodic counter event left
/// out), the firmware's background, IRQ and debug tasks (`_FW_SED`), the
/// UFO checks and updates (`_FW_UFO`), the context stores (`_FW_CSW`), the
/// power and clock changes (`_ALL_PWR`) and `FWACT`. Pinned to that
/// expression of the DDK's masks (`fwif::HWPERF_PROBE_FILTER`).
pub const PROBE_FILTER: u64 = ((mask_range(ev::HW_PMOOM_TAPAUSE, ev::HW_PMOOM_TARESUME)
    | mask_range(ev::HW_TDMKICK, ev::HW_NULLKICK))
    & !mask_value(HW_PERIODIC))
    | mask_range(ev::FW_BGSTART, ev::FW_DBGEND)
    | mask_value(ev::UFO)
    | mask_value(ev::CSW_START)
    | mask_value(ev::CSW_FINISHED)
    | mask_value(ev::CLKS_CHG)
    | mask_value(ev::GPU_STATE_CHG)
    | mask_value(ev::PWR_CHG)
    | mask_value(ev::FWACT);

/// `RGX_HWPERF_HW_PERIODIC` (`rgx_hwperf_common.h:114-115`), the 1 ms
/// counter event, left out of [`PROBE_FILTER`].
const HW_PERIODIC: u32 = 0x12;

/// Data masters (`RGX_HWPERF_DM`, `rogue/rgx_hwperf.h:156-163`): the `eDM`
/// of a FW or UFO packet.
pub mod dm {
    pub const GP: u32 = 0;
    pub const DM_2D: u32 = 1;
    pub const TA: u32 = 2;
    pub const DM_3D: u32 = 3;
    pub const CDM: u32 = 4;
    pub const RTU: u32 = 5;
    pub const SHG: u32 = 6;
    pub const TDM: u32 = 7;
}

/// `sizeof(RGX_HWPERF_HW_DATA)` up to its counter stream: 15 `u32`, so
/// `offsetof(..., aui32CountBlksStream)` is 60 (`rgx_hwperf_common.h:636-669`,
/// the assert at `:672`).
pub const HW_DATA_SIZE: usize = 60;
/// The smallest hardware-data payload the reader accepts: 56 bytes, the
/// 14 `u32` of `RGX_HWPERF_HW_DATA` from `ui32DMCyc` to `ui32KickEndTime`
/// (`rgx_hwperf_common.h:636-667`). The firmware's TA/3D packets on the AM62P
/// board carry exactly this much (no counter stream, no 60-byte tail), so
/// requiring `HW_DATA_SIZE` rejected every one (`tasks=0`).
pub const MIN_HW_DATA_SIZE: usize = 56;
/// `sizeof(RGX_HWPERF_FW_DATA)`: six `u32` (`rgx_hwperf_common.h:610-617`).
pub const FW_DATA_SIZE: usize = 24;
/// `offsetof(RGX_HWPERF_UFO_DATA, aui32StreamData)`: eight `u32`
/// (`rgx_hwperf_common.h:960-983`).
pub const UFO_DATA_SIZE: usize = 32;

/// `RGX_HWPERF_UFO_EV` (`rgx_hwperf_common.h:929-938`), the `eEvType` of a
/// UFO packet.
pub mod ufo_ev {
    pub const UPDATE: u32 = 0;
    pub const CHECK_SUCCESS: u32 = 1;
    pub const PRCHECK_SUCCESS: u32 = 2;
    pub const CHECK_FAIL: u32 = 3;
    pub const PRCHECK_FAIL: u32 = 4;
    pub const FORCE_UPDATE: u32 = 5;
}

/// `RGX_HWPERF_UFO_STREAMSIZE_MASK`/`_SHIFT` and `_STREAMOFFSET_MASK`
/// (`rgx_hwperf_common.h:585-590`): `ui32StreamInfo` is the element count in
/// bits 31..16 and the stream's byte offset in the payload in bits 15..0.
pub const UFO_STREAMSIZE_SHIFT: u32 = 16;
pub const UFO_STREAMOFFSET_MASK: u32 = 0xFFFF;

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    let w = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

fn u64_at(b: &[u8], off: usize) -> Option<u64> {
    Some(u32_at(b, off)? as u64 | (u32_at(b, off + 4)? as u64) << 32)
}

/// `RGX_HWPERF_V2_PACKET_HDR` (`rgx_hwperf_common.h:295-301`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hdr {
    /// `ui32Sig`, one of the `SIG_*`.
    pub sig: u32,
    /// `ui32Size & SIZE_MASK`: the whole packet, header included.
    pub size: u32,
    /// `eTypeId & TYPEID_EVENT_MASK`, one of [`ev`].
    pub ty: u32,
    /// `eTypeId` as written (thread, stream, OSID bits, `:357-362`).
    pub type_id: u32,
    /// `ui32Ordinal`, the packet's sequence number (a gap is a dropped
    /// packet, docs/notes/pvr-hwperf.md (b)).
    pub ordinal: u32,
    /// `ui64Timestamp`, in timer ticks.
    pub ts: u64,
}

/// The fields of `RGX_HWPERF_HW_DATA` (`rgx_hwperf_common.h:636-669`) that
/// tie a HW event to a kick.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HwData {
    /// `ui32DMCyc` (offset 0).
    pub dm_cyc: u32,
    /// `ui32FrameNum` (4).
    pub frame_num: u32,
    /// `ui32DMContext` (12), the firmware render context.
    pub dm_context: u32,
    /// `ui32WorkTarget` (16), the HWRT data for a TA or 3D.
    pub work_target: u32,
    /// `ui32ExtJobRef` (20), `ui32IntJobRef` (24): the client-CCB command
    /// header's job refs (`rogue/rgx_fwif_km.h:1395-1403`); 0 today, our
    /// command headers are zeroed (docs/notes/pvr-hwperf.md (b)).
    pub ext_job_ref: u32,
    pub int_job_ref: u32,
    /// `ui32TimeCorrIndex` (28).
    pub time_corr_index: u32,
}

/// `RGX_HWPERF_FW_DATA` (`rgx_hwperf_common.h:610-617`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FwData {
    /// `eDM` (offset 0), one of [`dm`].
    pub dm: u32,
    /// `ui32TimeCorrIndex` (16).
    pub time_corr_index: u32,
}

/// `RGX_HWPERF_UFO_DATA` (`rgx_hwperf_common.h:960-983`) and its first
/// stream element (`RGX_HWPERF_UFO_DATA_ELEMENT`, `:941-957`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UfoData {
    /// `eEvType` (offset 0), one of [`ufo_ev`].
    pub ev: u32,
    /// `ui32ExtJobRef` (12), `ui32IntJobRef` (16).
    pub ext_job_ref: u32,
    pub int_job_ref: u32,
    /// `ui32DMContext` (20).
    pub dm_context: u32,
    /// `eDM` (28), one of [`dm`].
    pub dm: u32,
    /// Elements in the stream (`ui32StreamInfo` bits 31..16).
    pub count: u32,
    /// The first element's `ui32FWAddr` and value: `ui32Value` for a check,
    /// `ui32NewValue` for an update (0, 0 without an element).
    pub addr: u32,
    pub value: u32,
}

/// What a packet carries after its header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// A HW event (`HWPERF_PACKET_IS_HW_TYPE`, `rgx_hwperf_common.h:176-180`).
    Hw(HwData),
    /// A FW event (`HWPERF_PACKET_IS_FW_TYPE`, `:183-185`).
    Fw(FwData),
    /// [`ev::UFO`].
    Ufo(UfoData),
    /// A type this reader does not decode (CSW, power, FWACT, or one it does
    /// not know): kept by its header only.
    Other,
}

/// One decoded packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet<'a> {
    /// Byte offset of the packet in the slice.
    pub off: usize,
    pub hdr: Hdr,
    pub event: Event,
    /// The bytes after the header (`hdr.size - HDR_SIZE`).
    pub payload: &'a [u8],
}

/// Why the reader stopped. Each names the byte offset of the packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// `ui32Sig` is none of the four signatures.
    BadSig { off: usize, sig: u32 },
    /// The size is below the header, above [`MAX_PACKET_SIZE`], not a
    /// multiple of [`PACKET_ALIGN`], or too small for the type's payload.
    BadSize { off: usize, size: u32 },
    /// The packet runs past the end of the slice (a header cut short, or a
    /// size larger than what is left).
    Truncated { off: usize, need: usize, have: usize },
}

fn is_hw(ty: u32) -> bool {
    (ev::HW_PMOOM_TAPAUSE..=ev::HW_PMOOM_TARESUME).contains(&ty) || (ev::HW_TDMKICK..=ev::HW_NULLKICK).contains(&ty)
}

fn is_fw(ty: u32) -> bool {
    (ev::FW_BGSTART..=ev::FW_DBGEND).contains(&ty)
}

fn decode(hdr: &Hdr, off: usize, p: &[u8]) -> Result<Event, Error> {
    let short = |min: usize| -> Result<(), Error> {
        if p.len() < min {
            Err(Error::BadSize { off, size: hdr.size })
        } else {
            Ok(())
        }
    };
    // Every read below is in range after the length checks; `unwrap_or(0)`
    // only spells that out without a panic path.
    let w = |o: usize| u32_at(p, o).unwrap_or(0);
    if is_hw(hdr.ty) {
        short(MIN_HW_DATA_SIZE)?;
        return Ok(Event::Hw(HwData {
            dm_cyc: w(0),
            frame_num: w(4),
            dm_context: w(12),
            work_target: w(16),
            ext_job_ref: w(20),
            int_job_ref: w(24),
            time_corr_index: w(28),
        }));
    }
    if is_fw(hdr.ty) {
        short(FW_DATA_SIZE)?;
        return Ok(Event::Fw(FwData { dm: w(0), time_corr_index: w(16) }));
    }
    if hdr.ty == ev::UFO {
        short(UFO_DATA_SIZE)?;
        let info = w(24);
        let count = info >> UFO_STREAMSIZE_SHIFT;
        let soff = (info & UFO_STREAMOFFSET_MASK) as usize;
        let mut u = UfoData {
            ev: w(0),
            ext_job_ref: w(12),
            int_job_ref: w(16),
            dm_context: w(20),
            dm: w(28),
            count,
            addr: 0,
            value: 0,
        };
        if count > 0 {
            // A check success is {addr, value}; a check fail
            // {addr, value, required}; an update {addr, old, new}
            // (`rgx_hwperf_common.h:941-957`).
            let val_at = match u.ev {
                ufo_ev::UPDATE | ufo_ev::FORCE_UPDATE => 8,
                _ => 4,
            };
            let (Some(a), Some(v)) = (u32_at(p, soff), u32_at(p, soff + val_at)) else {
                return Err(Error::BadSize { off, size: hdr.size });
            };
            u.addr = a;
            u.value = v;
        }
        return Ok(Event::Ufo(u));
    }
    Ok(Event::Other)
}

/// Walks the packets of one contiguous stretch of the HWPerf buffer (the
/// `[RIdx, WIdx)` range, or each of the two ranges after a wrap,
/// docs/notes/pvr-hwperf.md (c)). Yields each packet; on a malformed one it
/// yields the [`Error`] once and then stops, since the size of a bad packet
/// cannot be trusted to find the next one.
pub struct Reader<'a> {
    buf: &'a [u8],
    off: usize,
    done: bool,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Reader { buf, off: 0, done: false }
    }

    /// Bytes consumed so far (the next packet's offset).
    pub fn offset(&self) -> usize {
        self.off
    }

    fn next_packet(&mut self) -> Result<Packet<'a>, Error> {
        let off = self.off;
        let rest = &self.buf[off..];
        if rest.len() < HDR_SIZE {
            return Err(Error::Truncated { off, need: HDR_SIZE, have: rest.len() });
        }
        let sig = u32_at(rest, 0).unwrap_or(0);
        if !matches!(sig, SIG_V2 | SIG_V2A | SIG_V2B | SIG_V2C) {
            return Err(Error::BadSig { off, sig });
        }
        let size = u32_at(rest, 4).unwrap_or(0) & SIZE_MASK;
        let n = size as usize;
        if !(HDR_SIZE..=MAX_PACKET_SIZE).contains(&n) || !n.is_multiple_of(PACKET_ALIGN) {
            return Err(Error::BadSize { off, size });
        }
        if rest.len() < n {
            return Err(Error::Truncated { off, need: n, have: rest.len() });
        }
        let type_id = u32_at(rest, 8).unwrap_or(0);
        let hdr = Hdr {
            sig,
            size,
            ty: type_id & TYPEID_EVENT_MASK,
            type_id,
            ordinal: u32_at(rest, 12).unwrap_or(0),
            ts: u64_at(rest, 16).unwrap_or(0),
        };
        let payload = &rest[HDR_SIZE..n];
        let event = decode(&hdr, off, payload)?;
        self.off = off + n;
        Ok(Packet { off, hdr, event, payload })
    }
}

impl<'a> Iterator for Reader<'a> {
    type Item = Result<Packet<'a>, Error>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.done || self.off >= self.buf.len() {
            return None;
        }
        let r = self.next_packet();
        if r.is_err() {
            self.done = true;
        }
        Some(r)
    }
}

/// The engine a HW kick/finish pair runs on. Each has its own start and end
/// types; a finish closes the oldest open start of its lane (the firmware
/// runs one task a lane at a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// TA (geometry): `TAKICK` .. `TAFINISHED`.
    Ta,
    /// 3D (fragment): `3DKICK` .. `3DFINISHED`.
    ThreeD,
    /// Partial render 3D: `3DSPMKICK` .. `3DSPMFINISHED`.
    ThreeDSpm,
    /// 3D transfer: `3DTQKICK` .. `3DTQFINISHED`.
    ThreeDTq,
    /// Compute: `CDMKICK` .. `CDMFINISHED`.
    Cdm,
    /// TLA: `TLAKICK` .. `TLAFINISHED`.
    Tla,
    /// Transfer: `TDMKICK` .. `TDMFINISHED`.
    Tdm,
}

const LANES: usize = 7;

impl Lane {
    /// The lane a type starts (`Some((lane, true))`) or finishes
    /// (`Some((lane, false))`).
    pub fn of(ty: u32) -> Option<(Lane, bool)> {
        Some(match ty {
            ev::HW_TAKICK => (Lane::Ta, true),
            ev::HW_TAFINISHED => (Lane::Ta, false),
            ev::HW_3DKICK => (Lane::ThreeD, true),
            ev::HW_3DFINISHED => (Lane::ThreeD, false),
            ev::HW_3DSPMKICK => (Lane::ThreeDSpm, true),
            ev::HW_3DSPMFINISHED => (Lane::ThreeDSpm, false),
            ev::HW_3DTQKICK => (Lane::ThreeDTq, true),
            ev::HW_3DTQFINISHED => (Lane::ThreeDTq, false),
            ev::HW_CDMKICK => (Lane::Cdm, true),
            ev::HW_CDMFINISHED => (Lane::Cdm, false),
            ev::HW_TLAKICK => (Lane::Tla, true),
            ev::HW_TLAFINISHED => (Lane::Tla, false),
            ev::HW_TDMKICK => (Lane::Tdm, true),
            ev::HW_TDMFINISHED => (Lane::Tdm, false),
            _ => return None,
        })
    }

    fn idx(self) -> usize {
        self as usize
    }

    /// Every lane, in [`Summary::gpu_ticks`]'s order.
    pub const ALL: [Lane; LANES] =
        [Lane::Ta, Lane::ThreeD, Lane::ThreeDSpm, Lane::ThreeDTq, Lane::Cdm, Lane::Tla, Lane::Tdm];

    /// The data master a UFO packet names for this lane's fence checks
    /// (`RGX_HWPERF_DM`, [`dm`]): the 3D, partial-render 3D and 3D transfer
    /// lanes all check on the 3D data master.
    pub fn dm(self) -> u32 {
        match self {
            Lane::Ta => dm::TA,
            Lane::ThreeD | Lane::ThreeDSpm | Lane::ThreeDTq => dm::DM_3D,
            Lane::Cdm => dm::CDM,
            Lane::Tla => dm::DM_2D,
            Lane::Tdm => dm::TDM,
        }
    }

    /// Whether the render service kicks this lane's tasks: only then is the
    /// task's `ui32ExtJobRef` a render kick's `seq`, the number a [`Join`]
    /// knows. The transfer context numbers its jobs on its own
    /// (`transfer.rs`, `tq.seq`), so a transfer job's ref can equal that of a
    /// render kick still in the post ring.
    pub fn is_render(self) -> bool {
        matches!(self, Lane::Ta | Lane::ThreeD | Lane::ThreeDSpm)
    }

    /// The lane's name in the drain's record line ([`drain`]).
    pub fn name(self) -> &'static str {
        match self {
            Lane::Ta => "ta",
            Lane::ThreeD => "3d",
            Lane::ThreeDSpm => "3dspm",
            Lane::ThreeDTq => "3dtq",
            Lane::Cdm => "cdm",
            Lane::Tla => "tla",
            Lane::Tdm => "tdm",
        }
    }
}

/// One task on the GPU: its start and finish stamps and what the firmware
/// last did before it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    pub lane: Lane,
    /// The start packet's job refs and HWRT (see [`HwData`]).
    pub ext_job_ref: u32,
    pub int_job_ref: u32,
    pub work_target: u32,
    /// Start and finish stamps, in ticks.
    pub start: u64,
    pub finish: u64,
    /// The stamp of the last `FW_BGSTART` before the start (the firmware's
    /// take-up of the post, docs/notes/pvr-hwperf.md (b)), if any.
    pub bg: Option<u64>,
    /// When the task's own kick was posted, in the packets' ticks
    /// (`CR_TIMER`), joined through `ext_job_ref` ([`Join`]); `None` when
    /// there was no join, the ref was 0, the post time was gone, or the task
    /// is not a render kick's ([`Lane::is_render`]).
    pub post: Option<u64>,
    /// The GL context that submitted the task's kick, joined like `post`
    /// (the kick's `PvrRenderKick::ctx`, kept in the render's post ring);
    /// `None` when the join has no entry for the kick, `Some(0)` when the
    /// kick named no context. Also `None` for a task that is not a render
    /// kick's.
    ///
    /// Not the packet's `ui32DMContext`: the driver builds one firmware
    /// render context for the whole process (`render::ctx_init`, called once
    /// from driver/src/pvr_render.c), so every GL context's kicks carry the
    /// same value. Not `ui32WorkTarget` either: it names an HWRT dataset,
    /// picked by the target's size and samples (`render::hwrt_get`), so two
    /// contexts drawing targets of one size share it, and one context's
    /// frames move between the members of its pair.
    pub ctx: Option<u32>,
    /// The stamp of the previous task's finish on the same lane, if any.
    pub prev_finish: Option<u64>,
    /// The firmware's failed fence checks for this kick before it started:
    /// the UFO packets of type [`ufo_ev::CHECK_FAIL`] or
    /// [`ufo_ev::PRCHECK_FAIL`] whose `ui32ExtJobRef` and `eDM` match the
    /// task's ref and lane ([`Lane::dm`]), seen in the same stretch before
    /// its start. Each is one check the firmware made, found unmet and made
    /// again later; a packet counts once whatever its element count.
    ///
    /// The 3D and 3D transfer lanes check on one data master and number their
    /// jobs apart, so the context decides between them (`ui32DMContext`, the
    /// same field in HW and UFO packets, `rgx_hwperf_common.h:646`, `:974`):
    /// a 3D transfer job takes the checks of its own context only, and every
    /// other task leaves those of the transfer context (that of the stretch's
    /// first `3DTQKICK`) alone.
    pub ufo_fail: u32,
}

#[cfg(test)]
const EMPTY_TASK: Task = Task {
    lane: Lane::Ta,
    ext_job_ref: 0,
    int_job_ref: 0,
    work_target: 0,
    start: 0,
    finish: 0,
    bg: None,
    post: None,
    ctx: None,
    prev_finish: None,
    ufo_fail: 0,
};

/// Where a task's kick-to-start came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum K2s {
    /// From the task's own kick (`ext_job_ref` joined to a post time).
    Ref(u64),
    /// From the last `FW_BGSTART` before the start (the old mark): no post
    /// time was given or found, or it lay after the start (a clock mismatch,
    /// counted in [`Summary::k2s_neg_n`]).
    Fallback(u64),
}

/// The pair of readings that relates the CPU counter to `CR_TIMER`: taken
/// back to back before the frames (docs/notes/pvr-hwperf.md, "The clock and
/// its conversion").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockPair {
    /// `cntvct_el0` and its frequency (`cntfrq_el0`).
    pub cpu: u64,
    pub cpu_hz: u32,
    /// `RGX_CR_TIMER` read beside it and the GPU core clock in Hz (the timer
    /// counts [`CLOCKS_PER_TICK`] core clocks a tick).
    pub cr: u64,
    pub core_hz: u32,
}

impl ClockPair {
    /// A CPU counter value as a `CR_TIMER` value: `cr + (cpu - cpu0) *
    /// core_hz / (256 * cpu_hz)`, `None` for a zero clock or a result below 0.
    pub fn cpu_to_cr(&self, cpu: u64) -> Option<u64> {
        if self.cpu_hz == 0 || self.core_hz == 0 {
            return None;
        }
        let d = i128::from(cpu) - i128::from(self.cpu);
        let dcr = d * i128::from(self.core_hz) / (i128::from(CLOCKS_PER_TICK) * i128::from(self.cpu_hz));
        u64::try_from(i128::from(self.cr) + dcr).ok()
    }
}

/// What the join knows of one kick (`kick_times::PostSlot`): its post time
/// as a CPU counter value and the GL context that submitted it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Posted {
    pub cpu: u64,
    pub ctx: u32,
}

/// How [`summarize_with`] finds a kick's post time and GL context: the clock
/// pair and a lookup from a kick's `seq` (the packets' `ext_job_ref`) to what
/// was recorded when it was posted (`kick_times::PostRing::slot`).
#[derive(Clone, Copy)]
pub struct Join<'a> {
    pub clock: ClockPair,
    pub posted: &'a dyn Fn(u32) -> Option<Posted>,
}

impl Join<'_> {
    /// The kick of `ext`, or `None` for ref 0 or a kick the lookup lacks.
    fn lookup(&self, ext: u32) -> Option<Posted> {
        if ext == 0 {
            return None;
        }
        (self.posted)(ext)
    }
}

impl Task {
    /// The GPU time of the task: finish less start.
    pub fn gpu_ticks(&self) -> u64 {
        self.finish.saturating_sub(self.start)
    }

    /// The time from the kick to the start: from the firmware's last
    /// background-task start before it (its take-up of the KCCB command),
    /// or `None` without one in the stream.
    pub fn kick_to_start_ticks(&self) -> Option<u64> {
        self.k2s().map(|k| match k {
            K2s::Ref(t) | K2s::Fallback(t) => t,
        })
    }

    /// The kick-to-start and its source: from the task's own post time when
    /// the join gave one at or before the start, else from the last
    /// `FW_BGSTART`, else `None`.
    pub fn k2s(&self) -> Option<K2s> {
        if let Some(p) = self.post.filter(|&p| p <= self.start) {
            return Some(K2s::Ref(self.start - p));
        }
        Some(K2s::Fallback(self.start.saturating_sub(self.bg?)))
    }
}

/// Totals over a stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Packets read.
    pub packets: u32,
    /// Packets missing by the ordinals (the sum of every gap).
    pub dropped: u32,
    /// Packets of a type this reader keeps by the header only.
    pub other: u32,
    /// Tasks whose start and finish were both seen.
    pub tasks: u32,
    /// Tasks that did not fit in the output slice (counted in the sums).
    pub tasks_lost: u32,
    /// A finish with no open start on its lane, a start with no finish by the
    /// end, and a start that found [`MAX_OPEN`] already open.
    pub unmatched_finish: u32,
    pub open_at_end: u32,
    pub open_overflow: u32,
    /// GPU ticks summed over the tasks, per [`Lane`] in its order.
    pub gpu_ticks: [u64; LANES],
    /// Kick-to-start ticks summed over the tasks that had a `BGSTART` before
    /// them, and how many those were.
    pub kick_to_start_ticks: u64,
    pub kick_to_start_n: u32,
    /// Per [`Lane`]: the tasks, and the kick-to-start ticks and their count.
    pub lane_tasks: [u32; LANES],
    pub lane_kick_to_start_ticks: [u64; LANES],
    pub lane_kick_to_start_n: [u32; LANES],
    /// Per [`Lane`]: of those, how many were joined to their own kick
    /// (`k2s_ref_n`), and how many fell back to the `BGSTART` mark
    /// (`k2s_fb_n`). A task with neither mark is in neither.
    pub lane_k2s_ref_n: [u32; LANES],
    pub lane_k2s_fb_n: [u32; LANES],
    /// Tasks whose joined post time lay after their start (the clock pair
    /// is wrong or the ref is stale); they are in `k2s_fb_n`.
    pub k2s_neg_n: u32,
    /// UFO packets read (every [`ufo_ev`] type), and of them the failed
    /// checks ([`ufo_ev::CHECK_FAIL`], [`ufo_ev::PRCHECK_FAIL`]). A failed
    /// check is in a task's [`Task::ufo_fail`] when its kick started later in
    /// the same stretch; the rest (a kick that started in the next stretch,
    /// or more kicks waiting at once than [`UFO_PENDING`]) are only here.
    pub ufo: u32,
    pub ufo_fail: u32,
    /// Ticks from the first to the last packet's stamp.
    pub span_ticks: u64,
    /// The first packet's stamp: the zero of the kick lines' `start_ns` and
    /// `end_ns` ([`drain_log_with`]). `None` before any packet.
    pub first_ts: Option<u64>,
    /// Ticks the GPU ran at least one task, on any lane: the union of every
    /// task's [start, finish]. Two tasks that overlap (a TA and a 3D at once)
    /// count their shared time once here, twice in [`Summary::gpu_ticks`].
    /// A task still running at the end (`open_at_end`) is counted from its
    /// start to the last packet's stamp, not carried to the next drain.
    pub busy_ticks: u64,
    /// The part of `busy_ticks` that only those still-running tasks add.
    pub busy_open_ticks: u64,
    /// Times the union may be off ([`BUSY_SLOTS`]): more separate stretches
    /// than the slots (the oldest was summed early), or a task that reached
    /// back before a stretch already summed (stamps out of order; its
    /// earlier part is left out). 0: `busy_ticks` is exact.
    pub busy_cut: u32,
    /// The error that stopped the reader, if one did.
    pub error: Option<Error>,
}

/// Separate busy stretches [`summarize_with`] holds before it sums them. A
/// stretch is summed (and dropped) once no task can reach it again: it ends
/// at or before the earliest start of a task still running and before the
/// current packet. The stretches that end after the earliest running task's
/// start are joined into one: that task covers the gaps between them when
/// it finishes, or when it is counted to the end. So with the stamps in
/// packet order one stretch is held at most; the slots are for stamps out of
/// order. When they are full, the oldest stretch is summed early and
/// [`Summary::busy_cut`] counts it.
pub const BUSY_SLOTS: usize = 8;

/// The union of the tasks' [start, finish] intervals (no heap): disjoint
/// stretches sorted by start in a fixed array, and the sum of the ones
/// already dropped.
#[derive(Clone, Copy, Debug)]
struct Busy {
    held: [(u64, u64); BUSY_SLOTS],
    n: usize,
    /// Ticks of the stretches summed and dropped.
    summed: u64,
    /// The end of the last stretch summed: a task is never added before it.
    floor: Option<u64>,
    cut: u32,
}

impl Busy {
    const fn new() -> Self {
        Busy { held: [(0, 0); BUSY_SLOTS], n: 0, summed: 0, floor: None, cut: 0 }
    }

    fn sum_front(&mut self) {
        let (a, b) = self.held[0];
        self.summed += b - a;
        self.floor = Some(b);
        self.held.copy_within(1..self.n, 0);
        self.n -= 1;
    }

    /// Sum and drop the stretches that no task to come can reach: those that
    /// end at or before `bound` (the earliest running task's start, or the
    /// current stamp), and join the ones that end after the earliest running
    /// task's start `open_min` (the gaps between them lie inside that task).
    fn settle(&mut self, bound: u64, open_min: Option<u64>) {
        while self.n > 0 && self.held[0].1 <= bound {
            self.sum_front();
        }
        let Some(m) = open_min else { return };
        if let Some(i) = self.held[..self.n].iter().position(|&(_, e)| e > m) {
            if i + 1 < self.n {
                self.held[i].1 = self.held[self.n - 1].1;
                self.n = i + 1;
            }
        }
    }

    /// Add the interval [start, end].
    fn add(&mut self, start: u64, end: u64) {
        let mut a = start;
        let b = end.max(start);
        if let Some(f) = self.floor.filter(|&f| a < f) {
            self.cut += 1;
            a = f;
        }
        if b <= a {
            return;
        }
        // The held stretches that overlap or touch [a, b] are lo..hi (sorted
        // and disjoint, so every one before lo also starts before b: hi >= lo).
        let held = &self.held[..self.n];
        let lo = held.iter().position(|&(_, e)| e >= a).unwrap_or(self.n);
        let hi = held.iter().position(|&(s, _)| s > b).unwrap_or(self.n);
        if lo < hi {
            self.held[lo] = (a.min(self.held[lo].0), b.max(self.held[hi - 1].1));
            self.held.copy_within(hi..self.n, lo + 1);
            self.n -= hi - lo - 1;
            return;
        }
        let mut at = lo;
        if self.n == BUSY_SLOTS {
            self.cut += 1;
            if at == 0 {
                // Older than every held stretch: it is the one summed early.
                self.summed += b - a;
                self.floor = Some(b);
                return;
            }
            self.sum_front();
            at -= 1;
        }
        self.held.copy_within(at..self.n, at + 1);
        self.held[at] = (a, b);
        self.n += 1;
    }

    fn total(&self) -> u64 {
        self.summed + self.held[..self.n].iter().map(|&(a, b)| b - a).sum::<u64>()
    }
}

impl Summary {
    pub fn gpu_ticks_of(&self, lane: Lane) -> u64 {
        self.gpu_ticks[lane.idx()]
    }
}

/// Starts a lane can hold before their finishes (the firmware runs one task a
/// lane, so more than one is a stream the reader does not understand).
pub const MAX_OPEN: usize = 4;

#[derive(Clone, Copy)]
struct Open {
    ext: u32,
    int: u32,
    wt: u32,
    ts: u64,
    bg: Option<u64>,
    post: Option<u64>,
    ctx: Option<u32>,
    ufo_fail: u32,
}

/// Kicks [`summarize_with`] holds failed fence checks for until they start:
/// one entry per data master, `ui32ExtJobRef` and `ui32DMContext` (a kick
/// retried many times stays one entry). When all are taken, the oldest is dropped; its checks
/// stay in [`Summary::ufo_fail`] only.
pub const UFO_PENDING: usize = 8;

/// Failed checks waiting for their kick's start, oldest first.
struct UfoPending {
    e: [UfoCount; UFO_PENDING],
    n: usize,
}

#[derive(Clone, Copy)]
struct UfoCount {
    dm: u32,
    ext: u32,
    ctx: u32,
    count: u32,
}

impl UfoPending {
    const fn new() -> Self {
        UfoPending { e: [UfoCount { dm: 0, ext: 0, ctx: 0, count: 0 }; UFO_PENDING], n: 0 }
    }

    fn fail(&mut self, u: &UfoData) {
        let same = |e: &&mut UfoCount| (e.dm, e.ext, e.ctx) == (u.dm, u.ext_job_ref, u.dm_context);
        if let Some(e) = self.e[..self.n].iter_mut().find(same) {
            e.count += 1;
            return;
        }
        if self.n == UFO_PENDING {
            self.e.copy_within(1.., 0);
            self.n -= 1;
        }
        self.e[self.n] = UfoCount { dm: u.dm, ext: u.ext_job_ref, ctx: u.dm_context, count: 1 };
        self.n += 1;
    }

    /// The count for a task of `ext` in context `ctx` starting on `lane`,
    /// removed. `tq_ctx` is the transfer context, if known
    /// ([`Task::ufo_fail`]).
    fn take(&mut self, lane: Lane, ext: u32, ctx: u32, tq_ctx: Option<u32>) -> u32 {
        let mut count = 0;
        let mut kept = 0;
        for i in 0..self.n {
            let e = self.e[i];
            let own = if lane == Lane::ThreeDTq { e.ctx == ctx } else { Some(e.ctx) != tq_ctx };
            if e.dm == lane.dm() && e.ext == ext && own {
                count += e.count;
            } else {
                self.e[kept] = e;
                kept += 1;
            }
        }
        self.n = kept;
        count
    }
}

/// The transfer context of a stretch: `ui32DMContext` of its first
/// `3DTQKICK`, `None` without one.
fn tq_context(buf: &[u8]) -> Option<u32> {
    Reader::new(buf).map_while(Result::ok).find_map(|p| match p.event {
        Event::Hw(h) if p.hdr.ty == ev::HW_3DTQKICK => Some(h.dm_context),
        _ => None,
    })
}

/// Read every packet of `buf`, pair each lane's start with its finish, write
/// the tasks in finish order into `out`, and return the totals. Stops at the
/// first malformed packet and names it in [`Summary::error`]; what came before
/// it is summarised.
pub fn summarize(buf: &[u8], out: &mut [Task]) -> (Summary, usize) {
    summarize_with(buf, out, None)
}

/// [`summarize`] with the kick-to-start measured from each task's own kick
/// when `join` is given: the start packet's `ext_job_ref` (the kick's `seq`,
/// docs/notes/pvr-hwperf.md) names the post time. A task without one (ref 0,
/// a post time the ring overwrote, or a post after the start) falls back to
/// the last `FW_BGSTART`; the counts are in [`Summary`]. A task that is not a
/// render kick's ([`Lane::is_render`]: a transfer job) is never joined and
/// falls back the same way.
pub fn summarize_with(buf: &[u8], out: &mut [Task], join: Option<&Join>) -> (Summary, usize) {
    let mut n = 0usize;
    let mut s = for_each_task(buf, join, &mut |t, _| {
        if let Some(slot) = out.get_mut(n) {
            *slot = *t;
            n += 1;
        }
    });
    s.tasks_lost = s.tasks - n as u32;
    (s, n)
}

/// The walk under [`summarize_with`]: each task goes to `done` when its finish
/// is read, in finish order, with the first packet's stamp
/// ([`Summary::first_ts`]). Only the started tasks are held ([`MAX_OPEN`] a
/// lane), so any number of tasks can pass. The tasks still running at the end
/// never reach `done`; [`Summary::open_at_end`] and
/// [`Summary::open_overflow`] count them. [`Summary::tasks_lost`] stays 0.
fn for_each_task(buf: &[u8], join: Option<&Join>, done: &mut dyn FnMut(&Task, u64)) -> Summary {
    let mut s = Summary::default();
    let mut open: [[Option<Open>; MAX_OPEN]; LANES] = [[None; MAX_OPEN]; LANES];
    let mut prev_finish: [Option<u64>; LANES] = [None; LANES];
    let mut last_bg: Option<u64> = None;
    let mut last_ord: Option<u32> = None;
    let mut first_ts: Option<u64> = None;
    let mut last_ts = 0u64;
    let mut busy = Busy::new();
    let mut ufo = UfoPending::new();
    let tq_ctx = tq_context(buf);

    for r in Reader::new(buf) {
        let p = match r {
            Ok(p) => p,
            Err(e) => {
                s.error = Some(e);
                break;
            }
        };
        s.packets += 1;
        if let Some(o) = last_ord {
            s.dropped += p.hdr.ordinal.wrapping_sub(o).wrapping_sub(1);
        }
        last_ord = Some(p.hdr.ordinal);
        first_ts.get_or_insert(p.hdr.ts);
        s.span_ticks = p.hdr.ts.saturating_sub(first_ts.unwrap_or(p.hdr.ts));
        last_ts = last_ts.max(p.hdr.ts);

        match p.event {
            Event::Fw(_) if p.hdr.ty == ev::FW_BGSTART => last_bg = Some(p.hdr.ts),
            Event::Hw(h) => {
                let Some((lane, start)) = Lane::of(p.hdr.ty) else {
                    continue;
                };
                let q = &mut open[lane.idx()];
                if start {
                    let posted = join.filter(|_| lane.is_render()).and_then(|j| Some((j, j.lookup(h.ext_job_ref)?)));
                    match q.iter_mut().find(|e| e.is_none()) {
                        Some(slot) => {
                            *slot = Some(Open {
                                ext: h.ext_job_ref,
                                int: h.int_job_ref,
                                wt: h.work_target,
                                ts: p.hdr.ts,
                                bg: last_bg,
                                post: posted.and_then(|(j, p)| j.clock.cpu_to_cr(p.cpu)),
                                ctx: posted.map(|(_, p)| p.ctx),
                                ufo_fail: ufo.take(lane, h.ext_job_ref, h.dm_context, tq_ctx),
                            })
                        }
                        None => s.open_overflow += 1,
                    }
                } else {
                    // The oldest open start of the lane: slots fill from 0, and
                    // closing one shifts the rest down.
                    let Some(o) = q[0] else {
                        s.unmatched_finish += 1;
                        continue;
                    };
                    q.copy_within(1.., 0);
                    q[MAX_OPEN - 1] = None;
                    let t = Task {
                        lane,
                        ext_job_ref: o.ext,
                        int_job_ref: o.int,
                        work_target: o.wt,
                        start: o.ts,
                        finish: p.hdr.ts,
                        bg: o.bg,
                        post: o.post,
                        ctx: o.ctx,
                        prev_finish: prev_finish[lane.idx()],
                        ufo_fail: o.ufo_fail,
                    };
                    prev_finish[lane.idx()] = Some(p.hdr.ts);
                    busy.add(t.start, t.finish);
                    let open_min = open.iter().flatten().flatten().map(|o| o.ts).min();
                    busy.settle(open_min.map_or(p.hdr.ts, |m| m.min(p.hdr.ts)), open_min);
                    s.tasks += 1;
                    s.gpu_ticks[lane.idx()] += t.gpu_ticks();
                    s.lane_tasks[lane.idx()] += 1;
                    if let Some(m) = t.k2s() {
                        let k = match m {
                            K2s::Ref(k) => {
                                s.lane_k2s_ref_n[lane.idx()] += 1;
                                k
                            }
                            K2s::Fallback(k) => {
                                s.lane_k2s_fb_n[lane.idx()] += 1;
                                s.k2s_neg_n += u32::from(t.post.is_some());
                                k
                            }
                        };
                        s.kick_to_start_ticks += k;
                        s.kick_to_start_n += 1;
                        s.lane_kick_to_start_ticks[lane.idx()] += k;
                        s.lane_kick_to_start_n[lane.idx()] += 1;
                    }
                    done(&t, first_ts.unwrap_or(0));
                }
            }
            Event::Ufo(u) => {
                s.ufo += 1;
                if matches!(u.ev, ufo_ev::CHECK_FAIL | ufo_ev::PRCHECK_FAIL) {
                    s.ufo_fail += 1;
                    ufo.fail(&u);
                }
            }
            Event::Other => s.other += 1,
            _ => {}
        }
    }
    s.open_at_end = open.iter().flatten().filter(|e| e.is_some()).count() as u32;
    s.first_ts = first_ts;
    // The tasks still running: counted to the last stamp, after the union of
    // the finished ones is taken, so that what they add is known apart.
    let closed = busy.total();
    for o in open.iter().flatten().flatten() {
        busy.add(o.ts, last_ts);
    }
    s.busy_ticks = busy.total();
    s.busy_open_ticks = s.busy_ticks.saturating_sub(closed);
    s.busy_cut = busy.cut;
    s
}

/// GPU clocks a timer tick (`rogue/rgx_fwif_km.h:1900-1901`).
pub const CLOCKS_PER_TICK: u64 = 256;

/// Nanoseconds of `ticks` timer ticks at a core clock of `core_hz`
/// (`deltaCR * 256 / GPUfreq`, `rogue/rgx_fwif_km.h:1903-1909`); 0 at a clock
/// of 0.
pub fn ticks_to_ns(ticks: u64, core_hz: u64) -> u64 {
    if core_hz == 0 {
        return 0;
    }
    ((ticks as u128 * CLOCKS_PER_TICK as u128 * 1_000_000_000) / core_hz as u128) as u64
}

// ---- the drain (docs/notes/pvr-hwperf.md (c)) ---------------------------------

/// What [`drain`] read: the summary of the stretch and the firmware's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drained {
    pub summary: Summary,
    /// Where the stretch began (the caller's `from`) and the firmware's
    /// `ui32HWPerfWIdx`, `ui32HWPerfWrapCount`, `ui32HWPerfSize` and
    /// `ui32HWPerfDropCount` as read.
    pub from: u32,
    pub widx: u32,
    pub wrap: u32,
    pub size: u32,
    pub fw_drops: u32,
}

/// Firmware-heap offset of a firmware address (either data window,
/// `YdPvrKm::heap_fwaddr`: the window's base ORed with the offset).
fn fw_heap_off(fwaddr: u32) -> u32 {
    fwaddr & (FW_HEAP_SIZE - 1)
}

fn add(a: &mut Summary, b: &Summary) {
    a.packets += b.packets;
    a.dropped += b.dropped;
    a.other += b.other;
    a.tasks += b.tasks;
    a.tasks_lost += b.tasks_lost;
    a.unmatched_finish += b.unmatched_finish;
    a.open_at_end += b.open_at_end;
    a.open_overflow += b.open_overflow;
    for i in 0..LANES {
        a.gpu_ticks[i] += b.gpu_ticks[i];
        a.lane_tasks[i] += b.lane_tasks[i];
        a.lane_kick_to_start_ticks[i] += b.lane_kick_to_start_ticks[i];
        a.lane_kick_to_start_n[i] += b.lane_kick_to_start_n[i];
        a.lane_k2s_ref_n[i] += b.lane_k2s_ref_n[i];
        a.lane_k2s_fb_n[i] += b.lane_k2s_fb_n[i];
    }
    a.k2s_neg_n += b.k2s_neg_n;
    a.ufo += b.ufo;
    a.ufo_fail += b.ufo_fail;
    a.kick_to_start_ticks += b.kick_to_start_ticks;
    a.kick_to_start_n += b.kick_to_start_n;
    a.span_ticks += b.span_ticks;
    a.first_ts = a.first_ts.or(b.first_ts);
    a.busy_ticks += b.busy_ticks;
    a.busy_open_ticks += b.busy_open_ticks;
    a.busy_cut += b.busy_cut;
    a.error = a.error.or(b.error);
}

/// Read the packets the firmware wrote since byte `from` of its HWPerf
/// buffer, summarise them ([`summarize`], tasks into `out`), and hand the
/// space back to the firmware: `ui32HWPerfRIdx` is set to the write index
/// reached (`store_ridx`). The buffer and its control are found the way the
/// firmware finds them, through the OS init's `sHwPerfData` and
/// `sHwPerfRuntimeCfg.sHWPerfBuf`, so the context needs no field of its own.
/// `None`, with nothing read or written, when the firmware init did not set
/// HWPerf up (`FWINIT_HWPERF` clear: a size of 0).
///
/// The caller keeps `widx` as the next `from` (it equals the `RIdx` written),
/// so each call covers one stretch (a scene) and the firmware only drops
/// packets (`fw_drops`) when one stretch alone fills the buffer. A stretch
/// past a wrap mark is summarised as its two ranges, added: a task cut by the
/// wrap counts as open in one and unmatched in the other, and the ordinal gap
/// across it is not counted. The busy time is added too (the second range's
/// tasks come after the first's); the cut task is busy in the first range up
/// to its last stamp, and not after.
pub fn drain(k: &YdPvrKm, from: u32, out: &mut [Task]) -> Option<Drained> {
    drain_with(k, from, out, None)
}

/// [`drain`] with the kick-to-start joined to each task's own kick
/// ([`summarize_with`]).
pub fn drain_with(k: &YdPvrKm, from: u32, out: &mut [Task], join: Option<&Join>) -> Option<Drained> {
    let mut s = open_stretch(k, from)?;
    let mut n = 0usize;
    let mut summary = Summary::default();
    for bytes in s.ranges() {
        let (r, m) = summarize_with(bytes, out.get_mut(n..).unwrap_or(&mut []), join);
        n += m;
        add(&mut summary, &r);
    }
    s.d.summary = summary;
    s.release(k);
    Some(s.d)
}

/// The packets of one drain, still the host's: the firmware does not write
/// over them until [`Stretch::release`], so they can be walked again.
struct Stretch {
    /// The firmware's words; `summary` is the caller's to fill.
    d: Drained,
    hp: *mut u8,
    buf: *const u8,
    /// `[from, to)` byte ranges of `buf`: two after a wrap, else one and an
    /// empty one.
    at: [(u32, u32); 2],
}

impl Stretch {
    /// The stretch's bytes, in the firmware's order. An empty range is an
    /// empty slice.
    fn ranges(&self) -> [&[u8]; 2] {
        self.at.map(|(a, b)| {
            if b <= a {
                return &[][..];
            }
            // SAFETY: inside the buffer of `size` bytes fwinit allocated
            // ([`open_stretch`] bounds `at` by it).
            unsafe { core::slice::from_raw_parts(self.buf.wrapping_add(a as usize), (b - a) as usize) }
        })
    }

    /// Hand the space back to the firmware (`store_ridx`).
    fn release(&self, k: &YdPvrKm) {
        // A write index past the buffer is not the firmware's: leave RIdx.
        if self.d.widx <= self.d.size {
            store_ridx(k, self.hp, self.d.widx);
        }
    }
}

/// Find the packets since byte `from` and invalidate them for reading; `None`
/// with HWPerf off ([`drain`]).
fn open_stretch(k: &YdPvrKm, from: u32) -> Option<Stretch> {
    let osi = k.heap_cpu(k.fw_config_off + FW_CONFIG_HEAP_ALLOC_GRANULARITY);
    // SAFETY: the OS init's slot of the config region (built by fwinit).
    let (hp_fa, rc_fa) = unsafe { (rd32(osi, OSINIT_HWPERF_DATA), rd32(osi, OSINIT_HWPERF_RUNTIME_CFG)) };
    if hp_fa == 0 || rc_fa == 0 {
        return None;
    }
    let hp = k.heap_cpu(fw_heap_off(hp_fa));
    // The firmware writes the indices and the drop count in memory.
    k.invd(hp, HWPERFDATA_SIZE);
    let rc = k.heap_cpu(fw_heap_off(rc_fa));
    // SAFETY: the HWPerf data (40 bytes) and runtime configuration fwinit
    // allocated.
    let (size, widx, wrap, fw_drops, buf_fa) = unsafe {
        (
            rd32(hp, HWPERFDATA_SIZE_FIELD),
            rd32(hp, HWPERFDATA_WIDX),
            rd32(hp, HWPERFDATA_WRAP_COUNT),
            rd32(hp, HWPERFDATA_DROP_COUNT),
            rd32(rc, RUNTIME_HWPERFCFG_BUF),
        )
    };
    if size == 0 || buf_fa == 0 {
        return None;
    }
    let buf = k.heap_cpu(fw_heap_off(buf_fa));
    let (from_c, widx_c) = (from.min(size), widx.min(size));
    let wrap_end = if wrap > from_c && wrap <= size { wrap } else { size };
    let at = if widx_c >= from_c { [(from_c, widx_c), (0, 0)] } else { [(from_c, wrap_end), (0, widx_c)] };
    for (a, b) in at {
        if b > a {
            k.invd(buf.wrapping_add(a as usize), (b - a) as usize);
        }
    }
    let d = Drained { summary: Summary::default(), from, widx, wrap, size, fw_drops };
    Some(Stretch { d, hp, buf, at })
}

/// Write `ui32HWPerfRIdx` = `ridx` in the HWPerf data at `hp`, without
/// touching the firmware's `WIdx` and `WrapCount` beside it.
///
/// The three indices share one 12-byte struct and so one cache line
/// (`rogue/rgx_fwif_km.h:1670-1674`). Through a cached view, our write would
/// dirty the line and its write-back (a `flush`, or an eviction) would put
/// our stale copy of `WIdx` back over the firmware's (the FWCCB's lesson,
/// `ccb.rs:329-333`). The view is not cached: `pvr_fw_boot` maps the whole
/// carveout Normal non-cacheable (`K_MEM_ARM_NORMAL_NC`, the attribute
/// `dma_alloc_coherent` gives on arm64, `driver/src/pvr_fw_boot.c`), and
/// the HWPerf knob does not build without that attribute (the `#error`
/// beside `pvr_fw_hwperf_drain`). So the route is the one every other
/// firmware-shared word of ours takes (`wr32`, as the FWCCB's
/// `read_offset`), less the clean: one 32-bit volatile store, which writes
/// those four bytes and no others to memory, and no `flush` of the line
/// after it. (Through a cached view no store from the CPU is safe here: an
/// eviction writes the whole line back. Hence the build guard rather than a
/// cache operation.)
///
/// The barrier before it orders the reads of the packets before the
/// firmware may overwrite them; the one after it makes the store visible
/// before the caller goes on (the firmware polls `RIdx` when it next writes a
/// packet; it needs no doorbell).
fn store_ridx(k: &YdPvrKm, hp: *mut u8, ridx: u32) {
    k.fence();
    // SAFETY: `hp` is the 40-byte HWPerf data fwinit allocated (the caller's
    // read of it); offset 0 is `ui32HWPerfRIdx`, a word only the host writes.
    unsafe { wr32(hp, HWPERFDATA_RIDX, ridx) };
    k.fence();
}

/// [`drain`] and its record lines in the driver's log: one totals line, then
/// one line per lane (TA and 3D always, the others when they ran), each
/// field `name=value`, ticks raw and in ns at `core_hz` ([`ticks_to_ns`]).
/// Returns the write index reached (the next `from`), or -ENODEV.
pub fn drain_log(k: &YdPvrKm, from: u32, core_hz: u32) -> i32 {
    drain_log_with(k, from, core_hz, None)
}

/// One per-kick log line of [`drain_log_with`], as its `Display`:
/// `pvr-hwperf kick seq=S lane=L src=ref|fb|none k2s_ns=N gpu_ns=N post_ns=P
/// start_ns=N end_ns=N`. `post_ns` is the kick's post time on the GPU's
/// CR_TIMER scale in ns (the CPU post time through the clock pair,
/// [`Task::post`]), or `none` when the ring has no post time for it.
/// `start_ns` and `end_ns` are the task's start and finish stamps less the
/// window's first stamp `base` ([`Summary::first_ts`]), in ns: the firmware's
/// clock only. `ufo_fail=N` ([`Task::ufo_fail`]) follows when the drain read
/// at least one UFO packet (`ufo`), and is left out when the firmware sent
/// none, so a count of 0 means checked and never failed. `ctx=0xN` follows
/// when the line comes from a join (`join`, always so in [`drain_log_with`]):
/// the GL context that submitted the kick ([`Task::ctx`]), `0x0` for a kick
/// that named none, `none` when the post ring has no entry for it. A transfer
/// job's line (`lane=3dtq|tla|tdm`) has its own numbering in `seq`, so it is
/// never joined: `src=fb` or `none`, `post_ns=none`, `ctx=none`. New
/// fields go at the end, so older readers keep working.
struct KickLine<'a> {
    t: &'a Task,
    hz: u64,
    base: u64,
    ufo: bool,
    join: bool,
}

impl core::fmt::Display for KickLine<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let t = self.t;
        let (src, k2s) = match t.k2s() {
            Some(K2s::Ref(v)) => ("ref", v),
            Some(K2s::Fallback(v)) => ("fb", v),
            None => ("none", 0),
        };
        write!(
            f,
            "pvr-hwperf kick seq={} lane={} src={} k2s_ns={} gpu_ns={} post_ns=",
            t.ext_job_ref,
            t.lane.name(),
            src,
            ticks_to_ns(k2s, self.hz),
            ticks_to_ns(t.gpu_ticks(), self.hz)
        )?;
        match t.post {
            Some(p) => write!(f, "{}", ticks_to_ns(p, self.hz)),
            None => f.write_str("none"),
        }?;
        write!(
            f,
            " start_ns={} end_ns={}",
            ticks_to_ns(t.start.saturating_sub(self.base), self.hz),
            ticks_to_ns(t.finish.saturating_sub(self.base), self.hz)
        )?;
        if self.ufo {
            write!(f, " ufo_fail={}", t.ufo_fail)?;
        }
        if self.join {
            match t.ctx {
                Some(c) => write!(f, " ctx=0x{c:x}"),
                None => f.write_str(" ctx=none"),
            }?;
        }
        Ok(())
    }
}

/// The totals log line of [`drain_log_with`], as its `Display`. The busy
/// fields ([`Summary::busy_ticks`]) stand before `err=`, which stays last (its
/// value has spaces); the fields before them are as they were.
struct TotalsLine<'a> {
    d: &'a Drained,
    hz: u64,
}

impl core::fmt::Display for TotalsLine<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let (d, s, hz) = (self.d, &self.d.summary, self.hz);
        write!(
            f,
            "pvr-hwperf: from={} widx={} wrap={} size={} fw_drops={} packets={} dropped={} other={} tasks={} \
             unmatched={} open={} overflow={} span_ticks={} span_ns={} busy_ticks={} busy_ns={} busy_open_ns={} \
             busy_cut={} err={:?}",
            d.from,
            d.widx,
            d.wrap,
            d.size,
            d.fw_drops,
            s.packets,
            s.dropped,
            s.other,
            s.tasks,
            s.unmatched_finish,
            s.open_at_end,
            s.open_overflow,
            s.span_ticks,
            ticks_to_ns(s.span_ticks, hz),
            s.busy_ticks,
            ticks_to_ns(s.busy_ticks, hz),
            ticks_to_ns(s.busy_open_ticks, hz),
            s.busy_cut,
            s.error
        )
    }
}

/// Records [`drain_kicks`] writes at most (one drain's first tasks), whatever
/// its caller's slice holds. [`drain_log_with`] has no such limit.
pub const KICK_LINES: usize = 80;

/// [`drain_log`] with the kick-to-start joined to each task's own kick when
/// `join` is given: the same record lines, then the source line and one line
/// for every completed task, in finish order.
///
/// The totals stand before the kick lines, so the stretch is walked twice: once
/// for the totals and, after those lines, once more to print each task as its
/// finish is read. No task is stored, and the read index goes back to the
/// firmware after the last line. A task still running at the end has no line:
/// the totals line counts it (`open=`, and `overflow=` for a start that found
/// [`MAX_OPEN`] running on its lane).
pub fn drain_log_with(k: &YdPvrKm, from: u32, core_hz: u32, join: Option<&Join>) -> i32 {
    let Some(mut stretch) = open_stretch(k, from) else {
        crate::km_log!(k, Wrn, "pvr-hwperf: off (no buffer; CONFIG_YAKOGL_DRV_GPU_PVR_HWPERF)");
        return -crate::errno::ENODEV;
    };
    let mut summary = Summary::default();
    for bytes in stretch.ranges() {
        add(&mut summary, &for_each_task(bytes, join, &mut |_, _| {}));
    }
    stretch.d.summary = summary;
    let d = stretch.d;
    let s = &d.summary;
    let hz = u64::from(core_hz);
    crate::km_log!(k, Inf, "{}", TotalsLine { d: &d, hz });
    for lane in Lane::ALL {
        let i = lane.idx();
        if s.lane_tasks[i] == 0 && !matches!(lane, Lane::Ta | Lane::ThreeD) {
            continue;
        }
        crate::km_log!(
            k,
            Inf,
            "pvr-hwperf lane={} tasks={} gpu_ticks={} gpu_ns={} k2s_n={} k2s_ticks={} k2s_ns={} k2s_ref_n={} k2s_fb_n={}",
            lane.name(),
            s.lane_tasks[i],
            s.gpu_ticks[i],
            ticks_to_ns(s.gpu_ticks[i], hz),
            s.lane_kick_to_start_n[i],
            s.lane_kick_to_start_ticks[i],
            ticks_to_ns(s.lane_kick_to_start_ticks[i], hz),
            s.lane_k2s_ref_n[i],
            s.lane_k2s_fb_n[i]
        );
    }
    if let Some(j) = join {
        let hz = u64::from(core_hz);
        let (r, f) = (s.lane_k2s_ref_n.iter().sum::<u32>(), s.lane_k2s_fb_n.iter().sum::<u32>());
        crate::km_log!(
            k,
            Inf,
            "pvr-hwperf-k2s: source={} ref_n={} fb_n={} neg_n={} k2s_ns={} clock_cpu_hz={} clock_core_hz={}",
            k2s_source(r, f),
            r,
            f,
            s.k2s_neg_n,
            ticks_to_ns(s.kick_to_start_ticks, hz),
            j.clock.cpu_hz,
            j.clock.core_hz
        );
        let (base, ufo) = (s.first_ts.unwrap_or(0), s.ufo > 0);
        for bytes in stretch.ranges() {
            for_each_task(bytes, Some(j), &mut |t, _| {
                crate::km_log!(k, Inf, "{}", KickLine { t, hz, base, ufo, join: true });
            });
        }
    }
    stretch.release(k);
    d.widx.min(i32::MAX as u32) as i32
}

/// Which kick-to-start source a stretch used, from its counts of tasks
/// measured from their own kick (`ref_n`) and from the background stamp
/// (`fb_n`).
pub fn k2s_source(ref_n: u32, fb_n: u32) -> &'static str {
    match (ref_n, fb_n) {
        (0, 0) => "none",
        (_, 0) => "own-kick",
        (0, _) => "fw-bgstart",
        _ => "mixed",
    }
}

/// # Safety
/// `k` is the C driver's `struct yd_pvr_km` (see [`super::km::km`]), the
/// firmware structures built.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_hwperf_drain(k: *mut YdPvrKm, from: u32, core_clock_hz: u32) -> i32 {
    // SAFETY: the caller's contract.
    drain_log(unsafe { super::km::km(k) }, from, core_clock_hz)
}

/// The join's lookup over a render's post ring: kick `seq`'s post time and GL
/// context, as recorded by `kick_times::post_recorded`.
fn ring_posted(r: &super::render::YdPvrRender, seq: u32) -> Option<Posted> {
    r.post_ring.slot(seq).map(|e| Posted { cpu: e.t, ctx: e.ctx })
}

/// # Safety
/// `k` as [`yd_pvr_hwperf_drain`]; `r` the render service's state
/// (driver/src/pvr_render.c), not in use by a submit for the call.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_hwperf_drain_join(
    k: *mut YdPvrKm,
    r: *const super::render::YdPvrRender,
    from: u32,
    cpu_count: u64,
    cpu_hz: u32,
    cr_timer: u64,
    core_clock_hz: u32,
) -> i32 {
    // SAFETY: the caller's contract.
    let (k, r) = unsafe { (super::km::km(k), &*r) };
    let clock = ClockPair { cpu: cpu_count, cpu_hz, cr: cr_timer, core_hz: core_clock_hz };
    let posted = |seq: u32| ring_posted(r, seq);
    drain_log_with(k, from, core_clock_hz, Some(&Join { clock, posted: &posted }))
}

/// One task of a joined drain as [`yd_pvr_hwperf_drain_kicks`] hands it to
/// its caller (`struct yd_pvr_hwperf_kick`, yakogl_drivers.h): what a
/// [`KickLine`] prints, as numbers.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YdPvrHwperfKick {
    /// The kick's sequence (the packets' `ui32ExtJobRef`).
    pub seq: u32,
    /// The lane, in [`Lane::ALL`]'s order: 0 TA, 1 3D, 2 partial-render 3D,
    /// 3 3D transfer, 4 compute, 5 TLA, 6 transfer.
    pub lane: u32,
    /// The GL context that submitted the kick ([`Task::ctx`]), 0 for a kick
    /// that named none, [`KICK_CTX_NONE`] when the post ring has no entry.
    pub ctx: u32,
    /// [`KICK_K2S_REF`] when `k2s_ns` runs from the kick's own post,
    /// [`KICK_K2S_FB`] when from the firmware's background stamp; neither:
    /// no mark, `k2s_ns` is 0.
    pub flags: u32,
    /// Kick to start, the task's start and its finish less the drain's first
    /// stamp, in ns at the caller's core clock ([`ticks_to_ns`]).
    pub k2s_ns: u64,
    pub start_ns: u64,
    pub end_ns: u64,
}

pub const KICK_CTX_NONE: u32 = u32::MAX;
pub const KICK_K2S_REF: u32 = 1;
pub const KICK_K2S_FB: u32 = 2;

/// The record of task `t` ([`YdPvrHwperfKick`]); `base` is the drain's first
/// stamp ([`Summary::first_ts`]).
pub fn kick_record(t: &Task, hz: u64, base: u64) -> YdPvrHwperfKick {
    let (flags, k2s) = match t.k2s() {
        Some(K2s::Ref(v)) => (KICK_K2S_REF, v),
        Some(K2s::Fallback(v)) => (KICK_K2S_FB, v),
        None => (0, 0),
    };
    YdPvrHwperfKick {
        seq: t.ext_job_ref,
        lane: t.lane.idx() as u32,
        ctx: t.ctx.unwrap_or(KICK_CTX_NONE),
        flags,
        k2s_ns: ticks_to_ns(k2s, hz),
        start_ns: ticks_to_ns(t.start.saturating_sub(base), hz),
        end_ns: ticks_to_ns(t.finish.saturating_sub(base), hz),
    }
}

/// [`drain_log_with`] for a caller that reads the tasks itself: the same
/// joined drain, but limited: only the first `out.len()` tasks, and never more
/// than [`KICK_LINES`] (80) however long `out` is, are written
/// to `out` as records and no log line, except the totals line (a warning)
/// when the stretch is not whole: packets lost, a reader error, tasks
/// unpaired, or more tasks than `out` holds. Returns the write index reached
/// and the records written, or `None` when HWPerf is off.
pub fn drain_kicks(
    k: &YdPvrKm,
    from: u32,
    core_hz: u32,
    join: &Join,
    out: &mut [YdPvrHwperfKick],
) -> Option<(u32, u32)> {
    let mut stretch = open_stretch(k, from)?;
    let cap = out.len().min(KICK_LINES);
    let hz = u64::from(core_hz);
    let mut summary = Summary::default();
    let mut n = 0usize;
    // The records' zero is the stretch's first stamp, that of its first range.
    let mut base = None;
    for bytes in stretch.ranges() {
        let r = for_each_task(bytes, Some(join), &mut |t, first| {
            if n < cap {
                out[n] = kick_record(t, hz, base.unwrap_or(first));
                n += 1;
            }
        });
        base = base.or(r.first_ts);
        add(&mut summary, &r);
    }
    summary.tasks_lost = summary.tasks - n as u32;
    stretch.d.summary = summary;
    stretch.release(k);
    let d = stretch.d;
    let s = &d.summary;
    if d.fw_drops != 0
        || s.dropped != 0
        || s.error.is_some()
        || s.unmatched_finish != 0
        || s.open_at_end != 0
        || s.open_overflow != 0
        || s.tasks as usize > cap
    {
        crate::km_log!(k, Wrn, "{}", TotalsLine { d: &d, hz });
    }
    Some((d.widx, n as u32))
}

/// [`yd_pvr_hwperf_drain_join`] without its log lines: the tasks go to `out`
/// (`cap` records) and their count to `n`. Returns the write index reached,
/// or -ENODEV.
///
/// # Safety
/// As [`yd_pvr_hwperf_drain_join`]; `out` points at `cap` writable records
/// and `n` at a writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn yd_pvr_hwperf_drain_kicks(
    k: *mut YdPvrKm,
    r: *const super::render::YdPvrRender,
    from: u32,
    cpu_count: u64,
    cpu_hz: u32,
    cr_timer: u64,
    core_clock_hz: u32,
    out: *mut YdPvrHwperfKick,
    cap: u32,
    n: *mut u32,
) -> i32 {
    // SAFETY: the caller's contract.
    let (k, r, out) = unsafe { (super::km::km(k), &*r, core::slice::from_raw_parts_mut(out, cap as usize)) };
    let clock = ClockPair { cpu: cpu_count, cpu_hz, cr: cr_timer, core_hz: core_clock_hz };
    let posted = |seq: u32| ring_posted(r, seq);
    match drain_kicks(k, from, core_clock_hz, &Join { clock, posted: &posted }, out) {
        Some((widx, got)) => {
            // SAFETY: the caller's contract.
            unsafe { *n = got };
            widx.min(i32::MAX as u32) as i32
        }
        None => {
            // SAFETY: the caller's contract.
            unsafe { *n = 0 };
            -crate::errno::ENODEV
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Appends packets to a buffer laid out as the firmware would.
    struct Buf(Vec<u8>, u32);

    impl Buf {
        fn new() -> Self {
            Buf(Vec::new(), 1)
        }

        fn raw(&mut self, sig: u32, size: u32, type_id: u32, ordinal: u32, ts: u64, payload: &[u8]) {
            for w in [sig, size, type_id, ordinal] {
                self.0.extend_from_slice(&w.to_le_bytes());
            }
            self.0.extend_from_slice(&ts.to_le_bytes());
            self.0.extend_from_slice(payload);
        }

        fn pkt(&mut self, ty: u32, ts: u64, payload: &[u32]) {
            let mut p: Vec<u8> = payload.iter().flat_map(|w| w.to_le_bytes()).collect();
            while !p.len().is_multiple_of(PACKET_ALIGN) {
                p.push(0);
            }
            let ord = self.1;
            self.1 += 1;
            // Stream and thread bits above the event type, as the firmware
            // sets them (`rgx_hwperf_common.h:357-362`): the reader masks them.
            self.raw(SIG_V2B, (HDR_SIZE + p.len()) as u32, ty | 0x0001_8000, ord, ts, &p);
        }

        fn hw(&mut self, ty: u32, ts: u64, ext: u32, wt: u32) {
            let mut d = [0u32; HW_DATA_SIZE / 4];
            d[1] = 7; // ui32FrameNum
            d[3] = 0x1000; // ui32DMContext
            d[4] = wt;
            d[5] = ext;
            d[6] = ext + 100;
            self.pkt(ty, ts, &d);
        }

        fn fw(&mut self, ty: u32, ts: u64, dm: u32) {
            self.pkt(ty, ts, &[dm, 0, 0, 0, 3, 0]);
        }

        fn ufo(&mut self, ts: u64, ufo_ev: u32, dm: u32, tuple: &[u32]) {
            let n = if ufo_ev == ufo_ev::CHECK_SUCCESS { 2 } else { 3 };
            let count = (tuple.len() / n) as u32;
            let mut d = vec![ufo_ev, 0, 0, 0, 0, 0x1000, count << 16 | UFO_DATA_SIZE as u32, dm];
            d.extend_from_slice(tuple);
            self.pkt(ev::UFO, ts, &d);
        }
    }

    /// One mip kick: the firmware takes up the post, TA runs, the geometry
    /// fence is written, 3D runs, the fragment fence is written.
    fn kick(b: &mut Buf, t0: u64, seq: u32) {
        b.fw(ev::FW_BGSTART, t0, dm::GP);
        b.fw(ev::FW_BGEND, t0 + 5, dm::GP);
        b.hw(ev::HW_TAKICK, t0 + 30, seq, 0xA000);
        b.hw(ev::HW_TAFINISHED, t0 + 80, seq, 0xA000);
        b.ufo(t0 + 82, ufo_ev::UPDATE, dm::TA, &[0x7000, seq.wrapping_sub(1), seq]);
        b.ufo(t0 + 84, ufo_ev::CHECK_SUCCESS, dm::DM_3D, &[0x7000, seq]);
        b.hw(ev::HW_3DKICK, t0 + 90, seq, 0xA000);
        b.hw(ev::HW_3DFINISHED, t0 + 290, seq, 0xA000);
        b.ufo(t0 + 292, ufo_ev::UPDATE, dm::DM_3D, &[0x7040, seq.wrapping_sub(1), seq]);
    }

    #[test]
    fn well_formed_stream() {
        let mut b = Buf::new();
        kick(&mut b, 1000, 1);
        kick(&mut b, 5000, 2);
        b.pkt(ev::PWR_CHG, 6000, &[1, 2]);

        let pkts: Vec<_> = Reader::new(&b.0).collect::<Result<_, _>>().unwrap();
        assert_eq!(pkts.len(), 19);
        let ta = &pkts[2];
        assert_eq!(ta.off, 2 * (HDR_SIZE + FW_DATA_SIZE));
        assert_eq!(ta.hdr.ty, ev::HW_TAKICK);
        assert_eq!(ta.hdr.type_id, ev::HW_TAKICK | 0x0001_8000);
        assert_eq!(ta.hdr.ordinal, 3);
        assert_eq!(ta.hdr.ts, 1030);
        assert_eq!(ta.hdr.size as usize, HDR_SIZE + HW_DATA_SIZE + 4);
        assert_eq!(
            ta.event,
            Event::Hw(HwData {
                dm_cyc: 0,
                frame_num: 7,
                dm_context: 0x1000,
                work_target: 0xA000,
                ext_job_ref: 1,
                int_job_ref: 101,
                time_corr_index: 0
            })
        );
        assert_eq!(pkts[0].event, Event::Fw(FwData { dm: dm::GP, time_corr_index: 3 }));
        let Event::Ufo(u) = pkts[4].event else { panic!("{:?}", pkts[4]) };
        assert_eq!((u.ev, u.dm, u.count, u.addr, u.value), (ufo_ev::UPDATE, dm::TA, 1, 0x7000, 1));
        let Event::Ufo(u) = pkts[5].event else { panic!() };
        assert_eq!((u.ev, u.dm, u.addr, u.value), (ufo_ev::CHECK_SUCCESS, dm::DM_3D, 0x7000, 1));
        assert_eq!(pkts[18].event, Event::Other);

        let mut tasks = [Task {
            lane: Lane::Ta,
            ext_job_ref: 0,
            int_job_ref: 0,
            work_target: 0,
            start: 0,
            finish: 0,
            bg: None,
            post: None,
            ctx: None,
            prev_finish: None,
            ufo_fail: 0,
        }; 8];
        let (s, n) = summarize(&b.0, &mut tasks);
        assert_eq!(n, 4);
        assert_eq!(s.packets, 19);
        assert_eq!(s.dropped, 0);
        assert_eq!(s.other, 1);
        assert_eq!(s.tasks, 4);
        assert_eq!((s.unmatched_finish, s.open_at_end, s.open_overflow, s.tasks_lost), (0, 0, 0, 0));
        assert_eq!(s.error, None);
        assert_eq!(s.span_ticks, 5000);
        assert_eq!(s.gpu_ticks_of(Lane::Ta), 2 * 50);
        assert_eq!(s.gpu_ticks_of(Lane::ThreeD), 2 * 200);
        // Each TA starts 30 ticks after the BGSTART before it; each 3D 90.
        assert_eq!((s.kick_to_start_ticks, s.kick_to_start_n), (2 * 30 + 2 * 90, 4));

        assert_eq!(tasks[0].lane, Lane::Ta);
        assert_eq!((tasks[0].start, tasks[0].finish, tasks[0].bg), (1030, 1080, Some(1000)));
        assert_eq!(tasks[0].prev_finish, None);
        assert_eq!(tasks[1].lane, Lane::ThreeD);
        assert_eq!(tasks[1].gpu_ticks(), 200);
        assert_eq!(tasks[1].kick_to_start_ticks(), Some(90));
        assert_eq!((tasks[2].lane, tasks[2].ext_job_ref, tasks[2].int_job_ref), (Lane::Ta, 2, 102));
        assert_eq!(tasks[2].work_target, 0xA000);
        assert_eq!(tasks[2].prev_finish, Some(1080));
        assert_eq!(tasks[3].prev_finish, Some(1290));

        // A slice too small keeps the totals and counts what it lost.
        let (s2, n2) = summarize(&b.0, &mut tasks[..1]);
        assert_eq!((n2, s2.tasks, s2.tasks_lost), (1, 4, 3));
        assert_eq!(s2.gpu_ticks, s.gpu_ticks);
    }

    // ---- k2s joined by ext_job_ref ------------------------------------------

    /// Kicks 1..=n at t0 = 1000 * seq; each TA starts 30 ticks after its
    /// BGSTART and 3D 90 (see `kick`).
    fn stream(n: u32) -> Buf {
        let mut b = Buf::new();
        for seq in 1..=n {
            kick(&mut b, 1000 * u64::from(seq), seq);
        }
        b
    }

    /// Clock pair: CPU counter at 1 MHz reads 5000 when CR_TIMER reads 0;
    /// core clock 256 MHz makes one CR tick one CPU microsecond.
    const CLK: ClockPair = ClockPair { cpu: 5000, cpu_hz: 1_000_000, cr: 0, core_hz: 256_000_000 };

    /// [`run_posted`] with every kick of GL context 0 (none named).
    fn run(b: &Buf, post: &dyn Fn(u32) -> Option<u64>) -> (Summary, Vec<Task>) {
        run_posted(b, &|seq| post(seq).map(|cpu| Posted { cpu, ctx: 0 }))
    }

    fn run_posted(b: &Buf, posted: &dyn Fn(u32) -> Option<Posted>) -> (Summary, Vec<Task>) {
        let mut tasks = vec![
            Task {
                lane: Lane::Ta,
                ext_job_ref: 0,
                int_job_ref: 0,
                work_target: 0,
                start: 0,
                finish: 0,
                bg: None,
                post: None,
                ctx: None,
                prev_finish: None,
                ufo_fail: 0
            };
            16
        ];
        let j = Join { clock: CLK, posted };
        let (s, n) = summarize_with(&b.0, &mut tasks, Some(&j));
        tasks.truncate(n);
        (s, tasks)
    }

    #[test]
    fn kick_line_ends_with_the_post_time() {
        use std::string::ToString;
        // Kick 2 posted 500 us early; kick 3 has no post time in the ring.
        let post = |seq: u32| (seq != 3).then_some(5000 + 1000 * u64::from(seq) - if seq == 2 { 500 } else { 10 });
        let (s, t) = run(&stream(3), &post);
        let hz = CLK.core_hz.into();
        // The window starts at the first packet, kick 1's BGSTART at 1000.
        assert_eq!(s.first_ts, Some(1000));
        let line = |i: usize| KickLine { t: &t[i], hz, base: 1000, ufo: false, join: true }.to_string();
        assert_eq!(t.len(), 6);
        assert_eq!(
            line(0),
            "pvr-hwperf kick seq=1 lane=ta src=ref k2s_ns=40000 gpu_ns=50000 post_ns=990000 start_ns=30000 end_ns=80000 \
             ctx=0x0"
        );
        assert_eq!(
            line(2),
            "pvr-hwperf kick seq=2 lane=ta src=ref k2s_ns=530000 gpu_ns=50000 post_ns=1500000 start_ns=1030000 \
             end_ns=1080000 ctx=0x0"
        );
        // No post time for kick 3: the marker, and the task falls back; nor a
        // context.
        let l = line(4);
        assert!(l.starts_with("pvr-hwperf kick seq=3 lane=ta src=fb "), "{l}");
        assert!(l.ends_with(" post_ns=none start_ns=2030000 end_ns=2080000 ctx=none"), "{l}");
        // A line not from a join has no ctx field.
        let l = KickLine { t: &t[0], hz, base: 1000, ufo: false, join: false }.to_string();
        assert!(l.ends_with(" end_ns=80000"), "{l}");
    }

    #[test]
    fn kick_record_holds_the_kick_lines_numbers() {
        // As kick_line_ends_with_the_post_time: kick 2 posted 500 us early,
        // kick 3 with no post time in the ring.
        let post = |seq: u32| (seq != 3).then_some(5000 + 1000 * u64::from(seq) - if seq == 2 { 500 } else { 10 });
        let (_, t) = run(&stream(3), &post);
        let hz = CLK.core_hz.into();
        assert_eq!(
            kick_record(&t[0], hz, 1000),
            YdPvrHwperfKick {
                seq: 1,
                lane: 0,
                ctx: 0,
                flags: KICK_K2S_REF,
                k2s_ns: 40000,
                start_ns: 30000,
                end_ns: 80000
            }
        );
        let k = kick_record(&t[2], hz, 1000);
        assert_eq!((k.seq, k.flags, k.k2s_ns, k.start_ns, k.end_ns), (2, KICK_K2S_REF, 530000, 1030000, 1080000));
        // The 3D task of a kick is lane 1.
        assert_eq!(kick_record(&t[1], hz, 1000).lane, 1);
        // No post time: the fallback mark and no context.
        let k = kick_record(&t[4], hz, 1000);
        assert_eq!((k.seq, k.flags, k.ctx, k.start_ns, k.end_ns), (3, KICK_K2S_FB, KICK_CTX_NONE, 2030000, 2080000));
    }

    // ---- failed fence checks per kick (UFO CHECK_FAIL) -----------------------

    /// A UFO packet of `ufo_ev` on `dm` for the kick `ext`, one check-fail
    /// element {addr, value, required}.
    fn ufo_fail(b: &mut Buf, ts: u64, ufo_ev: u32, dm: u32, ext: u32) {
        let d = [ufo_ev, 0, 0, ext, ext + 100, 0x1000, 1 << 16 | UFO_DATA_SIZE as u32, dm, 0x7000, 0, 1];
        b.pkt(ev::UFO, ts, &d);
    }

    #[test]
    fn ufo_check_fails_count_on_their_own_kick() {
        use std::string::ToString;
        let mut b = Buf::new();
        kick(&mut b, 1000, 1);
        // Kick 2's TA fence failed twice and its 3D's partial-render check
        // once before they ran; kick 9 failed and never started here; a
        // CHECK_SUCCESS and an UPDATE are not failures.
        ufo_fail(&mut b, 1900, ufo_ev::CHECK_FAIL, dm::TA, 2);
        ufo_fail(&mut b, 1950, ufo_ev::CHECK_FAIL, dm::TA, 2);
        ufo_fail(&mut b, 1960, ufo_ev::PRCHECK_FAIL, dm::DM_3D, 2);
        ufo_fail(&mut b, 1970, ufo_ev::CHECK_FAIL, dm::TA, 9);
        kick(&mut b, 2000, 2);
        let pkts: Vec<_> = Reader::new(&b.0).collect::<Result<_, _>>().unwrap();
        let Event::Ufo(u) = pkts[9].event else { panic!("{:?}", pkts[9]) };
        assert_eq!(
            (u.ev, u.dm, u.ext_job_ref, u.count, u.addr, u.value),
            (ufo_ev::CHECK_FAIL, dm::TA, 2, 1, 0x7000, 0)
        );

        let mut out = [EMPTY_TASK; 4];
        let (s, n) = summarize(&b.0, &mut out);
        assert_eq!(n, 4);
        let got: Vec<_> = out.iter().map(|t| (t.ext_job_ref, t.lane, t.ufo_fail)).collect();
        assert_eq!(got, [(1, Lane::Ta, 0), (1, Lane::ThreeD, 0), (2, Lane::Ta, 2), (2, Lane::ThreeD, 1)]);
        // 3 UFO packets a kick, and the four failures.
        assert_eq!((s.ufo, s.ufo_fail, s.other), (2 * 3 + 4, 4, 0));

        let line = KickLine { t: &out[2], hz: 800_000_000, base: 1000, ufo: s.ufo > 0, join: false }.to_string();
        assert!(line.ends_with(" post_ns=none start_ns=329600 end_ns=345600 ufo_fail=2"), "{line}");
        let line = KickLine { t: &out[0], hz: 800_000_000, base: 1000, ufo: true, join: false }.to_string();
        assert!(line.ends_with(" ufo_fail=0"), "{line}");

        // Added over two ranges (a wrap), the counts sum.
        let mut sum = Summary::default();
        add(&mut sum, &s);
        add(&mut sum, &s);
        assert_eq!((sum.ufo, sum.ufo_fail), (2 * s.ufo, 2 * s.ufo_fail));
    }

    #[test]
    fn ufo_field_stays_out_without_ufo_packets() {
        use std::string::ToString;
        let b = timeline(&[(TA.0, TA.1, 100, 300)], None);
        let mut out = [EMPTY_TASK; 1];
        let (s, n) = summarize(&b.0, &mut out);
        assert_eq!((n, s.ufo, s.ufo_fail, out[0].ufo_fail), (1, 0, 0, 0));
        let line = KickLine { t: &out[0], hz: 800_000_000, base: 100, ufo: s.ufo > 0, join: false }.to_string();
        assert!(line.ends_with(" start_ns=0 end_ns=64000"), "{line}");
        assert!(!line.contains("ufo_fail"), "{line}");
    }

    #[test]
    fn ufo_pending_drops_the_oldest_kick_when_full() {
        let mut b = Buf::new();
        let n = UFO_PENDING as u32 + 1;
        for ext in 1..=n {
            ufo_fail(&mut b, u64::from(ext), ufo_ev::CHECK_FAIL, dm::TA, ext);
        }
        for ext in 1..=n {
            b.hw(ev::HW_TAKICK, 100 * u64::from(ext), ext, 0xA000);
            b.hw(ev::HW_TAFINISHED, 100 * u64::from(ext) + 50, ext, 0xA000);
        }
        let mut out = std::vec![EMPTY_TASK; n as usize];
        let (s, m) = summarize(&b.0, &mut out);
        assert_eq!((m as u32, s.ufo_fail), (n, n));
        // Kick 1's failure was dropped to make room; every later kick has its own.
        assert_eq!(out[0].ufo_fail, 0);
        assert!(out[1..].iter().all(|t| t.ufo_fail == 1));
        // A failure on the 3D data master is not the TA's.
        let mut c = Buf::new();
        ufo_fail(&mut c, 1, ufo_ev::CHECK_FAIL, dm::DM_3D, 5);
        c.hw(ev::HW_TAKICK, 10, 5, 0);
        c.hw(ev::HW_TAFINISHED, 20, 5, 0);
        c.hw(ev::HW_3DKICK, 30, 5, 0);
        c.hw(ev::HW_3DFINISHED, 40, 5, 0);
        let mut out = [EMPTY_TASK; 2];
        let _ = summarize(&c.0, &mut out);
        assert_eq!((out[0].lane, out[0].ufo_fail, out[1].lane, out[1].ufo_fail), (Lane::Ta, 0, Lane::ThreeD, 1));
    }

    // ---- the busy time: the union of the tasks over every lane ---------------

    /// The tasks of `spans` (lane's start and finish types, start, finish),
    /// their packets in stamp order, and `tail` an extra packet's stamp (a
    /// PWR_CHG) after them.
    fn timeline(spans: &[(u32, u32, u64, u64)], tail: Option<u64>) -> Buf {
        let mut ev: Vec<(u64, u32, u32)> = Vec::new();
        for (i, &(ty0, ty1, a, b)) in spans.iter().enumerate() {
            ev.push((a, ty0, i as u32 + 1));
            ev.push((b, ty1, i as u32 + 1));
        }
        ev.sort_by_key(|e| e.0);
        let mut buf = Buf::new();
        for (ts, ty, seq) in ev {
            buf.hw(ty, ts, seq, 0xA000);
        }
        if let Some(ts) = tail {
            buf.pkt(ev::PWR_CHG, ts, &[1, 2]);
        }
        buf
    }

    const TA: (u32, u32) = (ev::HW_TAKICK, ev::HW_TAFINISHED);
    const D3: (u32, u32) = (ev::HW_3DKICK, ev::HW_3DFINISHED);

    fn lane_sum(s: &Summary) -> u64 {
        s.gpu_ticks.iter().sum()
    }

    #[test]
    fn busy_counts_two_lanes_overlap_once() {
        // An application's TA (100..300) and a UI's 3D (200..500) at once:
        // 100 ticks shared. The lane sums count them twice; busy once.
        let b = timeline(&[(TA.0, TA.1, 100, 300), (D3.0, D3.1, 200, 500)], None);
        let (s, _) = summarize(&b.0, &mut []);
        assert_eq!((s.gpu_ticks_of(Lane::Ta), s.gpu_ticks_of(Lane::ThreeD)), (200, 300));
        assert_eq!(lane_sum(&s), 500);
        assert_eq!((s.busy_ticks, s.busy_open_ticks, s.busy_cut), (400, 0, 0));
        assert!(s.busy_ticks < lane_sum(&s));

        // The totals line: the new fields before err=, the old ones as they were.
        let d = Drained { summary: s, from: 0, widx: 352, wrap: 0, size: 4096, fw_drops: 0 };
        use std::string::ToString;
        assert_eq!(
            TotalsLine { d: &d, hz: 800_000_000 }.to_string(),
            "pvr-hwperf: from=0 widx=352 wrap=0 size=4096 fw_drops=0 packets=4 dropped=0 other=0 tasks=2 \
             unmatched=0 open=0 overflow=0 span_ticks=400 span_ns=128000 busy_ticks=400 busy_ns=128000 \
             busy_open_ns=0 busy_cut=0 err=None"
        );
        // The kick lines' start and end, from the first packet (100).
        let mut out = [EMPTY_TASK; 2];
        let (s, n) = summarize(&b.0, &mut out);
        assert_eq!((n, s.first_ts), (2, Some(100)));
        let l = KickLine { t: &out[1], hz: 800_000_000, base: 100, ufo: false, join: false }.to_string();
        assert!(l.ends_with(" gpu_ns=96000 post_ns=none start_ns=32000 end_ns=128000"), "{l}");
    }

    #[test]
    fn busy_leaves_the_gaps_out() {
        // Idle between the tasks: busy is the lane sum, and less than the span.
        let b = timeline(
            &[(TA.0, TA.1, 100, 200), (D3.0, D3.1, 300, 350), (TA.0, TA.1, 400, 450), (D3.0, D3.1, 450, 500)],
            Some(900),
        );
        let (s, _) = summarize(&b.0, &mut []);
        assert_eq!(lane_sum(&s), 250);
        assert_eq!((s.busy_ticks, s.busy_open_ticks, s.busy_cut), (250, 0, 0));
        assert_eq!(s.span_ticks, 800);
    }

    #[test]
    fn busy_counts_nested_tasks_inside_the_long_one() {
        // A long 3D (1000..9000) with 20 TAs inside it, each 100 ticks with a
        // gap after it: more separate stretches than BUSY_SLOTS, all inside
        // the 3D. Busy is the 3D alone, exact (no cut).
        let mut spans = std::vec![(D3.0, D3.1, 1000, 9000)];
        for i in 0..20u64 {
            spans.push((TA.0, TA.1, 1100 + 300 * i, 1200 + 300 * i));
        }
        assert!(spans.len() > BUSY_SLOTS);
        let b = timeline(&spans, None);
        let (s, _) = summarize(&b.0, &mut []);
        assert_eq!((s.tasks, lane_sum(&s)), (21, 8000 + 2000));
        assert_eq!((s.busy_ticks, s.busy_open_ticks, s.busy_cut), (8000, 0, 0));

        // A TA that starts before the 3D and ends inside it, and one that
        // starts inside and ends after it: the union runs from the first
        // start to the last end.
        let b = timeline(&[(TA.0, TA.1, 500, 1500), (D3.0, D3.1, 1000, 3000), (TA.0, TA.1, 2500, 3500)], None);
        let (s, _) = summarize(&b.0, &mut []);
        assert_eq!((lane_sum(&s), s.busy_ticks, s.busy_cut), (1000 + 2000 + 1000, 3000, 0));
    }

    #[test]
    fn busy_counts_a_running_task_to_the_last_stamp() {
        // The 3D starts at 1000 and has no finish by the drain; a TA runs
        // 1200..1300 inside it, and the last packet is at 1800. The 3D counts
        // 1000..1800; busy_open is what it adds beyond the TA.
        let mut b = Buf::new();
        b.hw(ev::HW_3DKICK, 1000, 9, 0xA000);
        b.hw(ev::HW_TAKICK, 1200, 10, 0xA000);
        b.hw(ev::HW_TAFINISHED, 1300, 10, 0xA000);
        b.pkt(ev::PWR_CHG, 1800, &[1, 2]);
        let (s, _) = summarize(&b.0, &mut []);
        assert_eq!((s.tasks, s.open_at_end, s.dropped, lane_sum(&s)), (1, 1, 0, 100));
        assert_eq!((s.busy_ticks, s.busy_open_ticks, s.busy_cut), (800, 700, 0));
    }

    #[test]
    fn busy_cut_counts_what_the_slots_could_not_hold() {
        // The array alone: BUSY_SLOTS + 1 separate stretches, with no settle.
        let mut u = Busy::new();
        for i in 0..=BUSY_SLOTS as u64 {
            u.add(100 * i, 100 * i + 10);
        }
        // The oldest was summed early: still exact, but counted.
        assert_eq!((u.total(), u.cut, u.n), (10 * (BUSY_SLOTS as u64 + 1), 1, BUSY_SLOTS));
        // A stretch that reaches back over the one summed early (0..10): its
        // part before that end is left out, the rest joins 100..110; counted.
        u.add(0, 105);
        assert_eq!((u.total(), u.cut, u.held[0]), (10 * (BUSY_SLOTS as u64 + 1) + 90, 2, (10, 110)));

        // A stream with the stamps out of order: a task stamped before a
        // stretch already summed is left out of busy, and counted.
        let mut b = Buf::new();
        b.hw(ev::HW_TAKICK, 100, 1, 0);
        b.hw(ev::HW_TAFINISHED, 200, 1, 0);
        b.hw(ev::HW_3DKICK, 20, 2, 0);
        b.hw(ev::HW_3DFINISHED, 50, 2, 0);
        let (s, _) = summarize(&b.0, &mut []);
        assert_eq!((lane_sum(&s), s.busy_ticks, s.busy_cut), (130, 100, 1));
    }

    #[test]
    fn clock_pair_converts_cpu_to_cr() {
        assert_eq!(CLK.cpu_to_cr(5000), Some(0));
        assert_eq!(CLK.cpu_to_cr(6500), Some(1500));
        assert_eq!(CLK.cpu_to_cr(4000), None, "before CR_TIMER's zero");
        assert_eq!(ClockPair { core_hz: 0, ..CLK }.cpu_to_cr(6000), None);
    }

    #[test]
    fn k2s_joins_each_task_to_its_own_kick() {
        // Kick 2 was posted long before the firmware took it up (BGSTART at
        // 2000, start at 2030): its own post at CR 1500 gives 530 and 590,
        // where the BGSTART mark says 30 and 90.
        let post = |seq: u32| Some(5000 + 1000 * u64::from(seq) - if seq == 2 { 500 } else { 10 });
        let (s, t) = run(&stream(3), &post);
        assert_eq!(t.len(), 6);
        let ta: Vec<_> = t.iter().filter(|t| t.lane == Lane::Ta).map(|t| (t.ext_job_ref, t.k2s())).collect();
        assert_eq!(ta, [(1, Some(K2s::Ref(40))), (2, Some(K2s::Ref(530))), (3, Some(K2s::Ref(40)))]);
        let d: Vec<_> = t.iter().filter(|t| t.lane == Lane::ThreeD).map(|t| t.kick_to_start_ticks()).collect();
        assert_eq!(d, [Some(100), Some(590), Some(100)]);
        assert_eq!((s.lane_k2s_ref_n[Lane::Ta.idx()], s.lane_k2s_fb_n[Lane::Ta.idx()]), (3, 0));
        assert_eq!(s.kick_to_start_ticks, 40 + 530 + 40 + 100 + 590 + 100);
        assert_eq!((s.kick_to_start_n, s.k2s_neg_n), (6, 0));
        // Without a join the old mark stays.
        let (s0, _) = summarize(&stream(3).0, &mut []);
        assert_eq!((s0.kick_to_start_ticks, s0.lane_k2s_ref_n, s0.lane_k2s_fb_n[0]), (3 * 120, [0; LANES], 3));
    }

    #[test]
    fn k2s_missing_ref_falls_back_and_is_counted() {
        // Kick 2 has no post time (ring overwrote it); kick 3's packets carry
        // ref 0 (a header nobody filled).
        let mut b = Buf::new();
        kick(&mut b, 1000, 1);
        kick(&mut b, 2000, 2);
        kick(&mut b, 3000, 0);
        let post = |seq: u32| (seq == 1).then_some(5000 + 1000 - 20);
        let (s, t) = run(&b, &post);
        assert_eq!(t[0].k2s(), Some(K2s::Ref(50)));
        assert_eq!(t[2].k2s(), Some(K2s::Fallback(30)));
        assert_eq!(t[4].k2s(), Some(K2s::Fallback(30)));
        let (r, f) = (s.lane_k2s_ref_n, s.lane_k2s_fb_n);
        assert_eq!((r[Lane::Ta.idx()], f[Lane::Ta.idx()], r[Lane::ThreeD.idx()], f[Lane::ThreeD.idx()]), (1, 2, 1, 2));
        assert_eq!(s.kick_to_start_n, 6);
        assert_eq!(s.k2s_neg_n, 0);
    }

    #[test]
    fn k2s_post_after_start_falls_back() {
        let post = |_: u32| Some(5000 + 900_000);
        let (s, t) = run(&stream(1), &post);
        assert_eq!(t[0].k2s(), Some(K2s::Fallback(30)));
        assert_eq!((s.k2s_neg_n, s.lane_k2s_fb_n[Lane::Ta.idx()], s.lane_k2s_ref_n[Lane::Ta.idx()]), (2, 1, 0));
    }

    #[test]
    fn k2s_ring_overrun_loses_only_the_old_kicks() {
        use super::super::kick_times::{PostRing, POST_RING as KT_RING};
        let n = KT_RING as u32 + 3;
        let mut ring = PostRing::default();
        for seq in 1..=n {
            ring.record(seq, 5000 + 1000 * u64::from(seq) - 10, 0);
        }
        // Kicks 1..=3 were overwritten by 9..=11.
        assert_eq!((ring.get(1), ring.get(3)), (None, None));
        assert!(ring.get(4).is_some() && ring.get(n).is_some());
        assert_eq!(ring.get(0), None);
        assert_eq!(ring.get(n + 1), None);
        let (s, t) = run(&stream(n), &|q| ring.get(q));
        for t in t.iter().filter(|t| t.lane == Lane::Ta) {
            let want = if t.ext_job_ref <= 3 { K2s::Fallback(30) } else { K2s::Ref(40) };
            assert_eq!(t.k2s(), Some(want), "ref {}", t.ext_job_ref);
        }
        assert_eq!((s.lane_k2s_ref_n[0], s.lane_k2s_fb_n[0]), (KT_RING as u32, 3));
    }

    // ---- the board path's join: the render's post ring and the clock pair ----

    /// The Join `yd_pvr_hwperf_drain_join` builds, over a render's post ring.
    fn drain_run(b: &Buf, r: &super::super::render::YdPvrRender) -> (Summary, Vec<Task>) {
        run_posted(b, &|seq| ring_posted(r, seq))
    }

    fn render() -> Box<super::super::render::YdPvrRender> {
        // SAFETY: the render service's state is plain data, all zero at start.
        Box::new(unsafe { core::mem::zeroed() })
    }

    #[test]
    fn wire_post_ring_records_and_looks_up_by_seq() {
        let mut r = render();
        for seq in 1..=3u32 {
            r.post_ring.record(seq, 5000 + 1000 * u64::from(seq) - 10, 0);
        }
        assert_eq!((r.post_ring.get(1), r.post_ring.get(3)), (Some(5990), Some(7990)));
        assert_eq!(r.post_ring.get(4), None);
        let (s, t) = drain_run(&stream(3), &r);
        assert!(t.iter().all(|t| matches!(t.k2s(), Some(K2s::Ref(_)))));
        assert_eq!((s.lane_k2s_ref_n[0], s.lane_k2s_fb_n[0], s.k2s_neg_n), (3, 0, 0));
        assert_eq!(k2s_source(s.lane_k2s_ref_n.iter().sum(), s.lane_k2s_fb_n.iter().sum()), "own-kick");
    }

    #[test]
    fn wire_post_ring_holds_64_kicks_and_each_task_joins_its_own() {
        use super::super::kick_times::POST_RING;
        const _: () = assert!(POST_RING >= 64);
        let mut r = render();
        for seq in 1..=64u32 {
            r.post_ring.record(seq, 5000 + 1000 * u64::from(seq) - 10, 0);
        }
        let (s, t) = drain_run(&stream(64), &r);
        assert!(!t.is_empty());
        assert!(t.iter().all(|t| matches!(t.k2s(), Some(K2s::Ref(_)))));
        assert_eq!((s.lane_k2s_ref_n[0], s.lane_k2s_fb_n[0], s.k2s_neg_n), (64, 0, 0));
        assert_eq!(k2s_source(s.lane_k2s_ref_n.iter().sum(), s.lane_k2s_fb_n.iter().sum()), "own-kick");
    }

    #[test]
    fn wire_post_ring_wraps_and_the_old_kick_is_a_counted_fallback() {
        use super::super::kick_times::POST_RING as KT_RING;
        let mut r = render();
        let n = KT_RING as u32 * 2 + 1;
        for seq in 1..=n {
            r.post_ring.record(seq, 5000 + 1000 * u64::from(seq) - 10, 0);
        }
        // Slot 1 now holds kick n (= 17); kicks 1 and 9 are gone, 10..=17 stay.
        assert_eq!((r.post_ring.get(1), r.post_ring.get(9)), (None, None));
        assert_eq!(r.post_ring.get(n), Some(5000 + 1000 * u64::from(n) - 10));
        let (s, _) = drain_run(&stream(n), &r);
        assert_eq!((s.lane_k2s_ref_n[0], s.lane_k2s_fb_n[0]), (KT_RING as u32, n - KT_RING as u32));
        assert_eq!(k2s_source(s.lane_k2s_ref_n[0], s.lane_k2s_fb_n[0]), "mixed");
    }

    #[test]
    fn wire_ref_not_in_ring_falls_back_and_ref_zero_never_joins() {
        let mut r = render();
        r.post_ring.record(1, 5990, 0);
        let mut b = Buf::new();
        kick(&mut b, 1000, 1);
        kick(&mut b, 2000, 77); // never posted through this render
        kick(&mut b, 3000, 0); // ext_job_ref 0

        // A post recorded for seq 0 is refused, so a ref-0 packet finds nothing.
        r.post_ring.record(0, 1, 0);
        assert_eq!(r.post_ring.get(0), None);
        let (s, t) = drain_run(&b, &r);
        assert_eq!(t[0].k2s(), Some(K2s::Ref(40)));
        assert_eq!(t[2].k2s(), Some(K2s::Fallback(30)));
        assert_eq!(t[4].k2s(), Some(K2s::Fallback(30)));
        assert_eq!((s.lane_k2s_ref_n[0], s.lane_k2s_fb_n[0], s.k2s_neg_n), (1, 2, 0));
        assert_eq!(k2s_source(0, 0), "none");
        assert_eq!(k2s_source(0, 2), "fw-bgstart");
    }

    #[test]
    fn wire_each_task_carries_the_gl_context_of_its_own_kick() {
        use std::string::ToString;
        // Two GL contexts take turns, as a page drawn into a texture (1) and
        // the window that shows it (2). Every packet names the same firmware
        // render context and HWRT (`kick` writes 0x1000 and 0xA000): only the
        // post ring tells the contexts apart.
        let mut r = render();
        for seq in 1..=4u32 {
            r.post_ring.record(seq, 5000 + 1000 * u64::from(seq) - 10, 2 - seq % 2);
        }
        let mut b = stream(4);
        kick(&mut b, 5000, 5); // no post recorded: no context known
        let (_, t) = drain_run(&b, &r);
        let got: Vec<_> = t.iter().map(|t| (t.ext_job_ref, t.lane, t.ctx)).collect();
        assert_eq!(
            got,
            [
                (1, Lane::Ta, Some(1)),
                (1, Lane::ThreeD, Some(1)),
                (2, Lane::Ta, Some(2)),
                (2, Lane::ThreeD, Some(2)),
                (3, Lane::Ta, Some(1)),
                (3, Lane::ThreeD, Some(1)),
                (4, Lane::Ta, Some(2)),
                (4, Lane::ThreeD, Some(2)),
                (5, Lane::Ta, None),
                (5, Lane::ThreeD, None),
            ]
        );
        assert!(t.iter().all(|t| t.work_target == 0xA000));
        let line = |i: usize| KickLine { t: &t[i], hz: 800_000_000, base: 1000, ufo: false, join: true }.to_string();
        assert!(line(3).starts_with("pvr-hwperf kick seq=2 lane=3d "), "{}", line(3));
        assert!(line(3).ends_with(" ctx=0x2"), "{}", line(3));
        assert!(line(8).ends_with(" post_ns=none start_ns=1289600 end_ns=1305600 ctx=none"), "{}", line(8));
    }

    // ---- transfer jobs: their own numbers, never a render kick's --------------

    /// The transfer context's `ui32DMContext` (the render's is `hw`'s 0x1000).
    const TQ_CTX: u32 = 0x2000;

    /// A transfer job's start and finish: `ext` is the transfer context's own
    /// job number (driver/rust/src/gpu/pvr/transfer.rs, `tq.seq`).
    fn tq_job(b: &mut Buf, ty: (u32, u32), start: u64, ext: u32) {
        for (ty, ts) in [(ty.0, start), (ty.1, start + 20)] {
            let mut d = [0u32; HW_DATA_SIZE / 4];
            (d[3], d[5]) = (TQ_CTX, ext);
            b.pkt(ty, ts, &d);
        }
    }

    const TQ: (u32, u32) = (ev::HW_3DTQKICK, ev::HW_3DTQFINISHED);
    const TDM: (u32, u32) = (ev::HW_TDMKICK, ev::HW_TDMFINISHED);
    const TLA: (u32, u32) = (ev::HW_TLAKICK, ev::HW_TLAFINISHED);

    #[test]
    fn a_transfer_job_never_takes_a_render_kicks_post_time() {
        use std::string::ToString;
        // Render kicks 1 and 2 are in the post ring. Transfer jobs 1 and 2
        // carry the same numbers: job 2 runs after render kick 2's post (its
        // post would pass for the job's own), job 1 before render kick 1's.
        let mut r = render();
        for seq in 1..=2u32 {
            r.post_ring.record(seq, 5000 + 1000 * u64::from(seq) - 10, 7);
        }
        let mut b = Buf::new();
        b.fw(ev::FW_BGSTART, 500, dm::GP);
        tq_job(&mut b, TQ, 530, 1);
        kick(&mut b, 1000, 1);
        kick(&mut b, 2000, 2);
        b.fw(ev::FW_BGSTART, 2500, dm::GP);
        tq_job(&mut b, TQ, 2530, 2);
        tq_job(&mut b, TDM, 2560, 2);
        tq_job(&mut b, TLA, 2590, 2);
        let (s, t) = drain_run(&b, &r);

        let (render_tasks, transfers): (Vec<&Task>, Vec<&Task>) =
            t.iter().partition(|t| matches!(t.lane, Lane::Ta | Lane::ThreeD));
        assert_eq!((render_tasks.len(), transfers.len()), (4, 4));
        for t in render_tasks {
            assert!(matches!(t.k2s(), Some(K2s::Ref(_))), "{t:?}");
            assert_eq!((t.post.is_some(), t.ctx), (true, Some(7)), "{t:?}");
        }
        for t in transfers {
            assert_eq!(
                (t.post, t.ctx, t.k2s()),
                (None, None, Some(K2s::Fallback(if t.lane == Lane::ThreeDTq { 30 } else { t.start - 2500 }))),
                "{t:?}"
            );
            let line = KickLine { t, hz: CLK.core_hz.into(), base: 500, ufo: false, join: true }.to_string();
            assert!(line.contains(" src=fb ") && line.contains(" post_ns=none "), "{line}");
            assert!(line.ends_with(" ctx=none"), "{line}");
            let k = kick_record(t, CLK.core_hz.into(), 500);
            assert_eq!((k.flags, k.ctx), (KICK_K2S_FB, KICK_CTX_NONE));
        }
        assert_eq!(s.k2s_neg_n, 0);
        assert_eq!(s.lane_k2s_ref_n[Lane::ThreeDTq.idx()], 0);
    }

    #[test]
    fn a_transfer_jobs_fence_checks_and_a_render_kicks_stay_apart() {
        // Both check on the 3D data master with the same number: the context
        // tells them apart, whichever of the two starts first.
        let fail = |b: &mut Buf, ts: u64, ctx: u32| {
            let d = [ufo_ev::CHECK_FAIL, 0, 0, 3, 0, ctx, 1 << 16 | UFO_DATA_SIZE as u32, dm::DM_3D, 0x7000, 0, 1];
            b.pkt(ev::UFO, ts, &d);
        };
        for tq_first in [true, false] {
            let mut b = Buf::new();
            fail(&mut b, 10, TQ_CTX);
            fail(&mut b, 11, 0x1000);
            fail(&mut b, 12, 0x1000);
            if tq_first {
                tq_job(&mut b, TQ, 100, 3);
            }
            b.hw(ev::HW_3DKICK, 200, 3, 0xA000);
            b.hw(ev::HW_3DFINISHED, 220, 3, 0xA000);
            if !tq_first {
                tq_job(&mut b, TQ, 300, 3);
            }
            let mut out = [EMPTY_TASK; 2];
            let (s, n) = summarize(&b.0, &mut out);
            assert_eq!((n, s.ufo_fail), (2, 3));
            for t in &out {
                let want = if t.lane == Lane::ThreeDTq { 1 } else { 2 };
                assert_eq!(t.ufo_fail, want, "tq_first {tq_first}: {t:?}");
            }
        }
    }

    #[test]
    fn ordinal_gap_and_unpaired() {
        let mut b = Buf::new();
        b.hw(ev::HW_3DFINISHED, 10, 0, 0); // a finish before any start
        b.1 += 2; // two packets the firmware could not place
        b.hw(ev::HW_TAKICK, 20, 0, 0); // never finished
        let (s, n) = summarize(&b.0, &mut []);
        assert_eq!((s.packets, s.dropped, n), (2, 2, 0));
        assert_eq!((s.unmatched_finish, s.open_at_end), (1, 1));
        assert_eq!(s.kick_to_start_n, 0);
    }

    #[test]
    fn hw_data_of_56_bytes_counts_as_a_task() {
        // The board's packets: 56 bytes of hardware data, no tail.
        let mut b = Buf::new();
        for (ty, ts) in [(ev::HW_3DKICK, 100), (ev::HW_3DFINISHED, 400)] {
            let mut d = [0u32; MIN_HW_DATA_SIZE / 4];
            d[3] = 0x1000;
            d[5] = 9;
            b.pkt(ty, ts, &d);
        }
        assert_eq!(b.0.len(), 2 * (HDR_SIZE + MIN_HW_DATA_SIZE));
        let mut out = [EMPTY_TASK; 4];
        let (s, n) = summarize(&b.0, &mut out);
        assert_eq!((s.packets, s.tasks, n, s.error), (2, 1, 1, None));

        // 48 bytes (a 52-byte payload pads to 56) is still refused.
        let mut c = Buf::new();
        c.pkt(ev::HW_3DKICK, 5, &[0u32; MIN_HW_DATA_SIZE / 4 - 2]);
        assert_eq!(
            Reader::new(&c.0).next(),
            Some(Err(Error::BadSize { off: 0, size: (HDR_SIZE + MIN_HW_DATA_SIZE - 8) as u32 }))
        );
    }

    #[test]
    fn truncated_packet() {
        let mut b = Buf::new();
        kick(&mut b, 1000, 1);
        let whole = b.0.len();
        b.hw(ev::HW_TAKICK, 2000, 2, 0);
        let cut = whole + HDR_SIZE + 10;
        let it: Vec<_> = Reader::new(&b.0[..cut]).collect();
        assert_eq!(it.len(), 10);
        assert!(it[..9].iter().all(|r| r.is_ok()));
        assert_eq!(it[9], Err(Error::Truncated { off: whole, need: HDR_SIZE + HW_DATA_SIZE + 4, have: HDR_SIZE + 10 }));

        // A header cut short.
        let it: Vec<_> = Reader::new(&b.0[..whole + 12]).collect();
        assert_eq!(it.last(), Some(&Err(Error::Truncated { off: whole, need: HDR_SIZE, have: 12 })));

        // The summary keeps what came before the cut.
        let (s, _) = summarize(&b.0[..cut], &mut []);
        assert_eq!((s.packets, s.tasks), (9, 2));
        assert!(matches!(s.error, Some(Error::Truncated { off, .. }) if off == whole));

        // A HW packet whose size leaves no room for RGX_HWPERF_HW_DATA.
        let mut c = Buf::new();
        c.pkt(ev::HW_3DKICK, 5, &[0, 0]);
        assert_eq!(Reader::new(&c.0).next(), Some(Err(Error::BadSize { off: 0, size: (HDR_SIZE + 8) as u32 })));
    }

    #[test]
    fn unknown_type() {
        let mut b = Buf::new();
        // A type no header defines (0x3A, below RGX_HWPERF_LAST_TYPE), and
        // one past the known range: kept by header, skipped by size.
        b.pkt(0x3A, 100, &[1, 2, 3, 4, 5]);
        b.pkt(0x7F00, 110, &[]);
        b.hw(ev::HW_TAKICK, 120, 9, 0);
        b.hw(ev::HW_TAFINISHED, 170, 9, 0);
        let pkts: Vec<_> = Reader::new(&b.0).collect::<Result<_, _>>().unwrap();
        assert_eq!(pkts.len(), 4);
        assert_eq!((pkts[0].hdr.ty, pkts[0].event, pkts[0].payload.len()), (0x3A, Event::Other, 24));
        assert_eq!((pkts[1].hdr.ty, pkts[1].event, pkts[1].payload.len()), (0x7F00, Event::Other, 0));
        let (s, _) = summarize(&b.0, &mut []);
        assert_eq!((s.packets, s.other, s.tasks, s.gpu_ticks_of(Lane::Ta)), (4, 2, 1, 50));
        assert_eq!(s.kick_to_start_n, 0);
    }

    #[test]
    fn bad_signature_and_size() {
        let mut b = Buf::new();
        b.fw(ev::FW_BGSTART, 1, dm::GP);
        let at = b.0.len();
        b.raw(0x1234_5678, 32, ev::FW_BGEND, 2, 2, &[0; 8]);
        b.fw(ev::FW_BGEND, 3, dm::GP);
        let it: Vec<_> = Reader::new(&b.0).collect();
        assert_eq!(it.len(), 2, "the reader stops at a bad packet");
        assert_eq!(it[1], Err(Error::BadSig { off: at, sig: 0x1234_5678 }));

        for size in [8u32, 28, MAX_PACKET_SIZE as u32 + 8] {
            let mut c = Buf::new();
            c.raw(SIG_V2, size, ev::FW_BGEND, 1, 0, &[0; 8]);
            assert_eq!(Reader::new(&c.0).next(), Some(Err(Error::BadSize { off: 0, size })));
        }
        // The high bits of ui32Size are not the size.
        let mut c = Buf::new();
        c.raw(SIG_V2C, 0xABCD_0000 | 24, ev::PWR_CHG, 1, 0, &[]);
        assert_eq!(Reader::new(&c.0).next().unwrap().unwrap().hdr.size, 24);
    }

    // ---- the drain and its read index over a fake firmware heap ----------------

    use super::super::fwif::{FW_CONFIG_HEAP_SIZE, RISCV_SHARED_UNCACHED_DATA0_BASE};
    use super::super::km::YdPvrKmOps;
    use core::cell::{Cell, RefCell};
    use core::ffi::c_void;
    use std::boxed::Box;
    use std::string::String;
    use std::vec::Vec;

    /// What the fake's hooks saw: every `flush` range and the fences.
    #[derive(Default)]
    struct Hooks {
        flushes: RefCell<Vec<(usize, usize)>>,
        fences: Cell<u32>,
        /// Every logged line, and the fences made before it (`store_ridx`
        /// fences, so 0 means the read index was not yet written).
        lines: RefCell<Vec<(String, u32)>>,
    }

    unsafe extern "C" fn rec_flush(ctx: *mut c_void, a: *const c_void, n: usize) {
        // SAFETY: ctx is the rig's `Hooks`.
        unsafe { &*(ctx as *const Hooks) }.flushes.borrow_mut().push((a as usize, n));
    }
    unsafe extern "C" fn no_range(_: *mut c_void, _: *const c_void, _: usize) {}
    unsafe extern "C" fn rec_fence(ctx: *mut c_void) {
        // SAFETY: as above.
        let h = unsafe { &*(ctx as *const Hooks) };
        h.fences.set(h.fences.get() + 1);
    }
    unsafe extern "C" fn no_wait(_: *mut c_void, _: u32) {}
    unsafe extern "C" fn rec_log(ctx: *mut c_void, _: u32, p: *const u8, n: usize) {
        // SAFETY: ctx is the rig's `Hooks`; p is the line's n bytes.
        let (h, b) = unsafe { (&*(ctx as *const Hooks), core::slice::from_raw_parts(p, n)) };
        h.lines.borrow_mut().push((String::from_utf8_lossy(b).into_owned(), h.fences.get()));
    }

    /// Heap offsets of the fake's objects in the main region.
    const HP: u32 = 0x100;
    const RC: u32 = 0x200;
    const BUF: u32 = 0x1000;
    const MAIN: u32 = 0x1_0000;

    /// A firmware heap with the OS init, the HWPerf data, the runtime
    /// configuration and a buffer of `size` bytes where fwinit puts them,
    /// and a producer that writes packets the way the firmware does
    /// (docs/notes/pvr-hwperf.md (c)): at `WIdx`, wrapping to 0 with
    /// `WrapCount` at the end of the data when a packet does not fit, never
    /// up to `RIdx`, counting what it cannot place in `DropCount`.
    struct Rig {
        mem: Vec<u64>,
        k: Box<YdPvrKm>,
        hooks: Box<Hooks>,
        _ops: Box<YdPvrKmOps>,
        size: u32,
        wraps: u32,
        /// The next packet's ordinal, for [`fw_events`].
        ordinal: u32,
    }

    impl Rig {
        /// `size` 0: HWPerf off (fwinit leaves the OS init's words 0).
        fn new(size: u32) -> Rig {
            let total = (MAIN + FW_CONFIG_HEAP_ALLOC_GRANULARITY + 0x100) as usize;
            let mut mem = std::vec![0u64; total / 8];
            let hooks: Box<Hooks> = Box::default();
            let ops = Box::new(YdPvrKmOps {
                ctx: &*hooks as *const Hooks as *mut c_void,
                flush: rec_flush,
                invd: no_range,
                fence: rec_fence,
                busy_wait_us: no_wait,
                log: rec_log,
                wait_irq_us: None,
            });
            // SAFETY: all-zero is the documented state before the first call.
            let mut k: Box<YdPvrKm> = Box::new(unsafe { core::mem::zeroed() });
            k.cpu = mem.as_mut_ptr() as *mut u8;
            k.size = total as u64;
            k.ops = &*ops;
            k.fw_main_size = MAIN;
            k.fw_config_off = FW_HEAP_SIZE - FW_CONFIG_HEAP_SIZE;
            let mut r = Rig { mem, k, hooks, _ops: ops, size, wraps: 0, ordinal: 1 };
            if size != 0 {
                assert!(BUF + size <= MAIN);
                let fa = |off: u32| RISCV_SHARED_UNCACHED_DATA0_BASE | off;
                let osi = MAIN + FW_CONFIG_HEAP_ALLOC_GRANULARITY;
                r.put(osi + OSINIT_HWPERF_DATA as u32, fa(HP));
                r.put(osi + OSINIT_HWPERF_RUNTIME_CFG as u32, fa(RC));
                r.put(HP + HWPERFDATA_SIZE_FIELD as u32, size);
                r.put(RC + RUNTIME_HWPERFCFG_BUF as u32, fa(BUF));
            }
            r
        }

        fn bytes(&mut self) -> &mut [u8] {
            // SAFETY: the Vec's own bytes.
            unsafe { core::slice::from_raw_parts_mut(self.mem.as_mut_ptr() as *mut u8, self.mem.len() * 8) }
        }

        fn put(&mut self, carveout_off: u32, v: u32) {
            let o = carveout_off as usize;
            self.bytes()[o..o + 4].copy_from_slice(&v.to_le_bytes());
        }

        fn get(&self, carveout_off: u32) -> u32 {
            // SAFETY: inside the carveout.
            unsafe { rd32(self.mem.as_ptr() as *const u8, carveout_off as usize) }
        }

        fn ridx(&self) -> u32 {
            self.get(HP + HWPERFDATA_RIDX as u32)
        }

        fn widx(&self) -> u32 {
            self.get(HP + HWPERFDATA_WIDX as u32)
        }

        fn drops(&self) -> u32 {
            self.get(HP + HWPERFDATA_DROP_COUNT as u32)
        }

        /// The firmware writes one packet; false when it had to drop it.
        fn fw_put(&mut self, pkt: &[u8]) -> bool {
            let (r, mut w, n) = (self.ridx(), self.widx(), pkt.len() as u32);
            let fits = if w >= r {
                if w + n < self.size {
                    true
                } else if n < r {
                    // The data ends at w; go on at 0.
                    self.put(HP + HWPERFDATA_WRAP_COUNT as u32, w);
                    self.wraps += 1;
                    w = 0;
                    true
                } else {
                    false
                }
            } else {
                w + n < r
            };
            if !fits {
                let d = self.drops();
                self.put(HP + HWPERFDATA_DROP_COUNT as u32, d + 1);
                return false;
            }
            let at = (BUF + w) as usize;
            self.bytes()[at..at + pkt.len()].copy_from_slice(pkt);
            self.put(HP + HWPERFDATA_WIDX as u32, w + n);
            true
        }

        /// `kicks` TA tasks, each a kick and a finish packet, from job ref
        /// `seq` on.
        fn fw_kicks(&mut self, b: &mut Buf, seq: u32, kicks: u32) {
            for j in seq..seq + kicks {
                for (ty, dt) in [(ev::HW_TAKICK, 0), (ev::HW_TAFINISHED, 50)] {
                    b.0.clear();
                    b.hw(ty, 1000 * u64::from(j) + dt, j, 0xA000);
                    let p = b.0.clone();
                    self.fw_put(&p);
                }
            }
        }
    }

    /// (1) After a drain the read index is the write index reached, written
    /// with one store between two fences and no clean of the line that holds
    /// the firmware's `WIdx`; the firmware's words are left as they were.
    #[test]
    fn drain_writes_read_index_back() {
        let mut r = Rig::new(4096);
        let mut b = Buf::new();
        r.fw_kicks(&mut b, 1, 3);
        let w = r.widx();
        assert_eq!((w, r.ridx()), (6 * 88, 0));

        let d = drain(&r.k, 0, &mut []).unwrap();
        assert_eq!((d.widx, d.summary.packets, d.summary.tasks), (w, 6, 3));
        assert_eq!(r.ridx(), w);
        assert_eq!((r.widx(), r.drops()), (w, 0), "WIdx and DropCount untouched");
        assert!(r.hooks.flushes.borrow().is_empty(), "no flush: {:?}", r.hooks.flushes.borrow());
        assert_eq!(r.hooks.fences.get(), 2);

        // The next stretch, from the index the caller kept.
        r.fw_kicks(&mut b, 4, 2);
        let d = drain(&r.k, d.widx, &mut []).unwrap();
        assert_eq!((d.from, d.summary.packets, d.summary.tasks), (w, 4, 2));
        assert_eq!(r.ridx(), w + 4 * 88);

        // A write index past the buffer is not believed: RIdx stays.
        r.put(HP + HWPERFDATA_WIDX as u32, 8192);
        let before = r.ridx();
        let _ = drain(&r.k, before, &mut []);
        assert_eq!(r.ridx(), before);
    }

    /// (2) A run that writes the buffer over many times: with the read index
    /// handed back after each drain, the firmware wraps instead of dropping,
    /// and every task comes out once, in order. The buffer is not a multiple
    /// of a task (two 88-byte packets), so the wrap mark is below the end.
    #[test]
    fn wrapped_buffer_drains_in_order_without_loss() {
        let size = 176 * 23 + 40;
        let mut r = Rig::new(size);
        let mut b = Buf::new();
        let mut out = std::vec![EMPTY_TASK; 64];
        let (mut seq, mut from, mut seen, mut packets) = (1u32, 0u32, Vec::new(), 0u32);
        for burst in 0..60u32 {
            // 1 to 20 tasks a stretch: never a whole buffer between drains.
            let kicks = 1 + burst * 7 % 20;
            r.fw_kicks(&mut b, seq, kicks);
            seq += kicks;
            let d = drain(&r.k, from, &mut out).unwrap();
            let s = d.summary;
            assert_eq!((s.error, s.dropped, s.unmatched_finish, s.open_at_end), (None, 0, 0, 0), "burst {burst}");
            assert_eq!(d.fw_drops, 0, "burst {burst}");
            assert_eq!(r.ridx(), d.widx);
            seen.extend(out[..s.tasks as usize].iter().map(|t| t.ext_job_ref));
            // One TA lane, no overlap: busy is the lane sum, wrapped or not.
            assert_eq!((s.busy_ticks, s.busy_cut), (s.gpu_ticks_of(Lane::Ta), 0), "burst {burst}");
            packets += s.packets;
            from = d.widx;
        }
        assert!(r.wraps >= 10, "the run wrapped {} times", r.wraps);
        assert_ne!(r.get(HP + HWPERFDATA_WRAP_COUNT as u32), size, "a wrap mark below the end");
        assert_eq!(seen, (1..seq).collect::<Vec<_>>());
        assert_eq!(packets, 2 * (seq - 1));
        assert_eq!(r.drops(), 0);

        // Without the read index (the drain before this change), the same
        // producer fills the buffer once and drops the rest.
        let mut q = Rig::new(size);
        q.fw_kicks(&mut b, 1, seq - 1);
        assert!(q.drops() > 0 && q.wraps == 0);
    }

    /// (3) With HWPerf off the drain reads nothing and writes nothing: the
    /// heap is byte for byte as before, and no hook ran.
    #[test]
    fn hwperf_off_writes_nothing() {
        let mut r = Rig::new(0);
        // Words where an enabled heap would have its indices, to see they stay.
        r.put(HP + HWPERFDATA_RIDX as u32, 0x5A5A_5A5A);
        r.put(HP + HWPERFDATA_WIDX as u32, 0x40);
        let before = r.mem.clone();
        assert!(drain(&r.k, 0, &mut []).is_none());
        assert!(r.mem == before);
        assert!(r.hooks.flushes.borrow().is_empty());
        assert_eq!(r.hooks.fences.get(), 0);

        // The size word 0 with the pointers set (the init refused the
        // buffer): also nothing.
        let mut r = Rig::new(4096);
        r.put(HP + HWPERFDATA_SIZE_FIELD as u32, 0);
        r.put(HP + HWPERFDATA_WIDX as u32, 0x40);
        let before = r.mem.clone();
        assert!(drain(&r.k, 0, &mut []).is_none());
        assert!(r.mem == before);
        assert_eq!(r.hooks.fences.get(), 0);
    }

    // ---- the drain's kick lines: any number of tasks --------------------------

    /// One stamped HW packet: (stamp, type, job ref).
    type Stamp = (u64, u32, u32);

    /// Have the firmware write `ev` in stamp order.
    fn fw_events(r: &mut Rig, ev: &mut [Stamp]) {
        ev.sort_by_key(|e| e.0);
        let mut b = Buf::new();
        // The ordinals run on across calls: none is a dropped packet.
        b.1 = r.ordinal;
        for &(ts, ty, seq) in ev.iter() {
            b.0.clear();
            b.hw(ty, ts, seq, 0xA000);
            assert!(r.fw_put(&b.0));
        }
        r.ordinal = b.1;
    }

    /// Kicks `seqs`, kick `seq` at T = 1000 * seq: its TA runs T .. T + 1000 +
    /// d and its 3D T + 500 .. T + 1500 + e, so each lane holds two started
    /// tasks for a while and the lanes overlap; d and e differ between kicks,
    /// so a finish paired with the wrong start changes the times.
    fn overlapped(seqs: core::ops::RangeInclusive<u32>) -> Vec<Stamp> {
        let mut ev = Vec::new();
        for seq in seqs {
            let t = 1000 * u64::from(seq);
            ev.push((t, TA.0, seq));
            ev.push((ta_end(seq), TA.1, seq));
            ev.push((t + 500, D3.0, seq));
            ev.push((d3_end(seq), D3.1, seq));
        }
        ev
    }

    fn ta_end(seq: u32) -> u64 {
        1000 * u64::from(seq) + 1001 + u64::from(seq % 7)
    }

    fn d3_end(seq: u32) -> u64 {
        1000 * u64::from(seq) + 1501 + u64::from(seq % 11)
    }

    /// The kick lines of [`overlapped`] joined under [`CLK`] (one tick is
    /// 1000 ns), each post 10 ticks before its TA's start, in finish order.
    fn overlapped_lines(seqs: core::ops::RangeInclusive<u32>, base: u64) -> Vec<String> {
        let mut want = Vec::new();
        for seq in seqs {
            let t = 1000 * u64::from(seq);
            for (lane, start, end) in [("ta", t, ta_end(seq)), ("3d", t + 500, d3_end(seq))] {
                want.push((
                    end,
                    std::format!(
                        "pvr-hwperf kick seq={seq} lane={lane} src=ref k2s_ns={} gpu_ns={} post_ns={} start_ns={} \
                         end_ns={} ctx=0x3",
                        (start - (t - 10)) * 1000,
                        (end - start) * 1000,
                        (t - 10) * 1000,
                        (start - base) * 1000,
                        (end - base) * 1000
                    ),
                ));
            }
        }
        want.sort_by_key(|w| w.0);
        want.into_iter().map(|w| w.1).collect()
    }

    fn posted_10_early(seq: u32) -> Option<Posted> {
        Some(Posted { cpu: 5000 + 1000 * u64::from(seq) - 10, ctx: 3 })
    }

    fn kick_lines(r: &Rig) -> Vec<String> {
        r.hooks.lines.borrow().iter().map(|l| l.0.clone()).filter(|l| l.starts_with("pvr-hwperf kick ")).collect()
    }

    fn totals_line(r: &Rig) -> String {
        r.hooks.lines.borrow().iter().map(|l| l.0.clone()).find(|l| l.starts_with("pvr-hwperf: ")).unwrap()
    }

    /// 220 tasks, then six TA starts and one 3D start that never finish: a line
    /// for every completed task, and the rest counted on the totals line, four
    /// as open and two as more than the lane's places ([`MAX_OPEN`]).
    #[test]
    fn drain_log_prints_every_completed_task_and_counts_the_open_ones() {
        let mut r = Rig::new(48_000);
        let mut ev = overlapped(1..=110);
        for seq in 111..=116 {
            ev.push((200_000 + u64::from(seq), TA.0, seq));
        }
        ev.push((200_500, D3.0, 117));
        assert_eq!(MAX_OPEN, 4);
        fw_events(&mut r, &mut ev);
        let w = r.widx();

        let join = Join { clock: CLK, posted: &posted_10_early };
        assert_eq!(drain_log_with(&r.k, 0, CLK.core_hz, Some(&join)), w as i32);

        let got = kick_lines(&r);
        assert_eq!(got.len(), 220);
        assert_eq!(got, overlapped_lines(1..=110, 1000));
        let totals = totals_line(&r);
        assert!(totals.contains(" tasks=220 unmatched=0 open=5 overflow=2 "), "{totals}");
        assert!(totals.ends_with(" err=None"), "{totals}");
        // The totals stand first, and the packets were the host's until the
        // last line was out.
        assert!(r.hooks.lines.borrow()[0].0.starts_with("pvr-hwperf: "));
        assert!(r.hooks.lines.borrow().iter().all(|l| l.1 == 0));
        assert_eq!((r.ridx(), r.hooks.fences.get()), (w, 2));

        // Without a join there are no kick lines, as before.
        let mut q = Rig::new(48_000);
        fw_events(&mut q, &mut overlapped(1..=2));
        drain_log(&q.k, 0, CLK.core_hz);
        assert!(kick_lines(&q).is_empty());
        assert_eq!(q.ridx(), q.widx());
    }

    /// A stretch past the wrap mark: the lines of both ranges, timed from the
    /// first range's first stamp. (A task the mark cuts in two has no line;
    /// [`drain`] counts it as open and unmatched.)
    #[test]
    fn drain_log_prints_both_ranges_of_a_wrapped_stretch() {
        // 352 bytes a kick: 100 end at 35200, 36 more at 47872, and no packet
        // fits after them, so the wrap mark falls between two kicks.
        let mut r = Rig::new(47_952);
        fw_events(&mut r, &mut overlapped(1..=100));
        let from = drain(&r.k, 0, &mut []).unwrap().widx;
        fw_events(&mut r, &mut overlapped(103..=138));
        assert_eq!((r.widx(), r.wraps), (47_872, 0));
        fw_events(&mut r, &mut overlapped(141..=200));
        assert_eq!((r.widx(), r.wraps), (60 * 352, 1));

        let join = Join { clock: CLK, posted: &posted_10_early };
        drain_log_with(&r.k, from, CLK.core_hz, Some(&join));
        let mut want = overlapped_lines(103..=138, 103_000);
        want.extend(overlapped_lines(141..=200, 103_000));
        assert_eq!(kick_lines(&r), want);
        assert!(totals_line(&r).contains(" tasks=192 unmatched=0 open=0 overflow=0 "));
        assert_eq!(r.ridx(), r.widx());
    }

    /// [`drain_kicks`] keeps its limit: [`KICK_LINES`] records however long the
    /// caller's slice is, and the totals line when tasks did not fit.
    #[test]
    fn drain_kicks_writes_at_most_kick_lines_records() {
        let mut r = Rig::new(48_000);
        fw_events(&mut r, &mut overlapped(1..=50));
        let join = Join { clock: CLK, posted: &posted_10_early };
        let zero = YdPvrHwperfKick { seq: 0, lane: 0, ctx: 0, flags: 0, k2s_ns: 0, start_ns: 0, end_ns: 0 };
        let mut out = [zero; 120];
        let (widx, n) = drain_kicks(&r.k, 0, CLK.core_hz, &join, &mut out).unwrap();
        assert_eq!((widx, n as usize, r.ridx()), (r.widx(), KICK_LINES, widx));
        // Finish order: kick 1's TA first, kick 40's 3D the last that fits.
        assert_eq!((out[0].seq, out[0].lane, out[0].start_ns, out[0].end_ns), (1, 0, 0, (ta_end(1) - 1000) * 1000));
        assert_eq!((out[79].seq, out[79].lane, out[79].end_ns), (40, 1, (d3_end(40) - 1000) * 1000));
        assert_eq!(out[80], zero);
        assert!(totals_line(&r).contains(" tasks=100 "));
        assert!(kick_lines(&r).is_empty());
    }

    #[test]
    fn masks_and_clock() {
        assert_eq!(mask_value(ev::HW_TAKICK), 1 << 8);
        assert_eq!(mask_value(ev::UFO), 1 << 0x38);
        // 800 MHz: one tick is 256 / 800e6 s = 320 ns.
        assert_eq!(ticks_to_ns(1, 800_000_000), 320);
        assert_eq!(ticks_to_ns(2812, 800_000_000), 899_840);
        assert_eq!(ticks_to_ns(5, 0), 0);
    }
}
