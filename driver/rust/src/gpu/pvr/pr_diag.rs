// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Decoders for the partial-render stall dump (docs/notes/pvr-render-pool.md,
//! "Design: the firmware's partial render").
//!
//! When a render stops, the board log must say why: the firmware's assert
//! buffer, the HWRT's partial-render state, the command words the firmware was
//! given, and which allocation an address belongs to. Each is a pure function
//! over a byte or word slice, so it builds and tests on the host with no MMIO;
//! the caller reads the memory and logs the line. There is no allocator: a
//! decoder returns borrowed slices and fixed arrays, and a formatter writes
//! one log line into a [`core::fmt::Write`].
//!
//! The same decoders serve the dump of the first kick that had a partial
//! render and completed (`render.rs`, `pr_dump_poll`), with the firmware's
//! trace ([`FwTrace`], [`fmt_trace`]).
//!
//! Only offsets pinned in [`super::fwif`] are used. The words of the HWRT's
//! `sRTACtl` are printed raw: their inner offsets are not pinned yet.

use super::fwif::{
    FILE_INFO_BUF_INFO, FILE_INFO_BUF_LINE_NUM, FILE_INFO_BUF_PATH, HWRTDATA_CLEANUP_EXECUTED,
    HWRTDATA_CLEANUP_SUBMITTED, HWRTDATA_FLAGS, HWRTDATA_HAS_LAST_TA, HWRTDATA_PARTIAL_RENDERED, HWRTDATA_RTA_CTL,
    HWRTDATA_RTA_CTL_SIZE, HWRTDATA_SIZE, HWRTDATA_STATE,
};
use core::fmt::{self, Write};

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    let w = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
}

/// The bytes of `b` before the first NUL (all of `b` without one).
fn cstr(b: &[u8]) -> &[u8] {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    &b[..n]
}

/// Write `b` as lossy ASCII: bytes outside printable ASCII show as `?`.
fn put_ascii(w: &mut dyn Write, b: &[u8]) -> fmt::Result {
    for &c in b {
        w.write_char(if (0x20..0x7f).contains(&c) { c as char } else { '?' })?;
    }
    Ok(())
}

/// A firmware assert: `RGXFWIF_FILE_INFO_BUF`, text borrowed from the buffer
/// and cut at its NUL.
#[derive(Debug, PartialEq, Eq)]
pub struct FwAssert<'a> {
    pub path: &'a [u8],
    pub info: &'a [u8],
    pub line: u32,
}

/// Decode the `RGXFWIF_FILE_INFO_BUF` at `TRACEBUF_ASSERT_BUF`. `None` when
/// the path is empty (no assert) or `b` is too short to hold the buffer.
pub fn assert_buf(b: &[u8]) -> Option<FwAssert<'_>> {
    let line = u32_at(b, FILE_INFO_BUF_LINE_NUM)?;
    let path = cstr(&b[FILE_INFO_BUF_PATH..FILE_INFO_BUF_INFO]);
    if path.is_empty() {
        return None;
    }
    let info = cstr(&b[FILE_INFO_BUF_INFO..FILE_INFO_BUF_LINE_NUM]);
    Some(FwAssert { path, info, line })
}

/// `render: stall: FW assert <path>:<line> <info>`
pub fn fmt_assert(w: &mut dyn Write, a: &FwAssert) -> fmt::Result {
    w.write_str("render: stall: FW assert ")?;
    put_ascii(w, a.path)?;
    write!(w, ":{} ", a.line)?;
    put_ascii(w, a.info)
}

/// Words of `sRTACtl`.
pub const RTA_CTL_WORDS: usize = HWRTDATA_RTA_CTL_SIZE / 4;

/// The partial-render state of an `RGXFWIF_HWRTDATA`.
#[derive(Debug, PartialEq, Eq)]
pub struct HwrtPrState {
    /// `eState`.
    pub state: u32,
    /// `ui32HWRTDataFlags`.
    pub flags: u32,
    /// `sCleanupState.ui32SubmittedCommands`.
    pub cleanup_submitted: u32,
    /// `sCleanupState.ui32ExecutedCommands`.
    pub cleanup_executed: u32,
    /// The words of `sRTACtl`, raw.
    pub rta_ctl: [u32; RTA_CTL_WORDS],
}

impl HwrtPrState {
    pub fn has_last_ta(&self) -> bool {
        self.flags & HWRTDATA_HAS_LAST_TA != 0
    }
    pub fn partial_rendered(&self) -> bool {
        self.flags & HWRTDATA_PARTIAL_RENDERED != 0
    }
}

/// Decode the HWRTDATA image `b` (`HWRTDATA_SIZE` bytes). `None` if shorter.
pub fn hwrt_pr_state(b: &[u8]) -> Option<HwrtPrState> {
    if b.len() < HWRTDATA_SIZE {
        return None;
    }
    let mut rta_ctl = [0u32; RTA_CTL_WORDS];
    for (i, w) in rta_ctl.iter_mut().enumerate() {
        *w = u32_at(b, HWRTDATA_RTA_CTL + 4 * i)?;
    }
    Some(HwrtPrState {
        state: u32_at(b, HWRTDATA_STATE)?,
        flags: u32_at(b, HWRTDATA_FLAGS)?,
        cleanup_submitted: u32_at(b, HWRTDATA_CLEANUP_SUBMITTED)?,
        cleanup_executed: u32_at(b, HWRTDATA_CLEANUP_EXECUTED)?,
        rta_ctl,
    })
}

/// One line: `render: stall: HWRT state=<n> flags=0x<hex>[ HAS_LAST_TA][
/// PARTIAL_RENDERED] cleanup submitted=<n> executed=<n> rta_ctl=<hex words>`.
pub fn fmt_hwrt_pr_state(w: &mut dyn Write, s: &HwrtPrState) -> fmt::Result {
    write!(w, "render: stall: HWRT state={} flags=0x{:08x}", s.state, s.flags)?;
    if s.has_last_ta() {
        w.write_str(" HAS_LAST_TA")?;
    }
    if s.partial_rendered() {
        w.write_str(" PARTIAL_RENDERED")?;
    }
    write!(w, " cleanup submitted={} executed={} rta_ctl=", s.cleanup_submitted, s.cleanup_executed)?;
    for (i, v) in s.rta_ctl.iter().enumerate() {
        write!(w, "{}{:08x}", if i == 0 { "" } else { " " }, v)?;
    }
    Ok(())
}

/// Words per line of a command dump.
pub const CMD_WORDS_PER_LINE: usize = 8;

/// Lines a dump of `words` takes.
pub fn cmd_word_lines(words: &[u32]) -> usize {
    words.len().div_ceil(CMD_WORDS_PER_LINE)
}

/// Line `n` of a command image as indexed words, 8 per line:
/// `render: stall: <label> dk[<i>]: w w w w w w w w`, `i` the index of the
/// line's first word (two columns wide, as the existing `c3d[]` lines). The
/// last line holds the remainder. Nothing is written past the last line.
pub fn cmd_words(w: &mut dyn Write, label: &str, words: &[u32], n: usize) -> fmt::Result {
    cmd_line(w, STALL, label, " dk[", words, n)
}

/// The same line in the form tools/cts/pvr-cmd3d-decode.py parses: its
/// pattern wants `c3d[`, `cmd3d[` or `cgeom[` directly before the index, so
/// a label cannot sit between the kind and the bracket. The script searches
/// the line, so the `render: stall: ` prefix is fine.
pub fn cmd_words_decodable(w: &mut dyn Write, kind: &str, words: &[u32], n: usize) -> fmt::Result {
    cmd_line(w, STALL, kind, "[", words, n)
}

/// The stall dump's line prefix, and the completed kick's: not a stall line,
/// tools/cts/pr-verdict.py counts those as a stop.
const STALL: &str = "render: stall: ";
const PR: &str = "render: pr: ";

fn cmd_line(w: &mut dyn Write, prefix: &str, label: &str, open: &str, words: &[u32], n: usize) -> fmt::Result {
    let first = n * CMD_WORDS_PER_LINE;
    let chunk = words.get(first..).unwrap_or(&[]);
    let chunk = &chunk[..chunk.len().min(CMD_WORDS_PER_LINE)];
    if chunk.is_empty() {
        return Ok(());
    }
    write!(w, "{}{}{}{:2}]:", prefix, label, open, first)?;
    for v in chunk {
        write!(w, " {:08x}", v)?;
    }
    Ok(())
}

/// The range `(name, base, size)` holding `addr`: its name and the offset.
pub fn name_addr<'a>(addr: u64, ranges: &[(&'a str, u64, u64)]) -> Option<(&'a str, u64)> {
    ranges.iter().find_map(|&(n, base, size)| {
        let off = addr.checked_sub(base)?;
        (off < size).then_some((n, off))
    })
}

/// `<name>+0x<off>` or `unmapped`.
pub fn fmt_addr(w: &mut dyn Write, r: Option<(&str, u64)>) -> fmt::Result {
    match r {
        Some((n, off)) => write!(w, "{}+0x{:x}", n, off),
        None => w.write_str("unmapped"),
    }
}

/// One command image: a header line `render: stall: <kind>: <n> words`, then
/// its word lines in the form tools/cts/pvr-cmd3d-decode.py parses.
fn cmd_section(w: &mut dyn Write, kind: &str, words: &[u32]) -> fmt::Result {
    writeln!(w, "render: stall: {}: {} words", kind, words.len())?;
    for n in 0..cmd_word_lines(words) {
        cmd_words_decodable(w, kind, words, n)?;
        w.write_char('\n')?;
    }
    Ok(())
}

/// The whole knob-on partial-render section of a stall dump. Every line starts
/// `render: stall: ` (tools/cts/pr-verdict.py counts them as stall lines) and
/// ends in a newline. The caller passes what it has already read; `None` means
/// it could not read that buffer. Lines, in order:
///
/// 1. `FW assert <path>:<line> <info>`, `FW assert none` (buffer read, no
///    assert) or `FW assert unread`;
/// 2. the HWRT line of [`fmt_hwrt_pr_state`], or `HWRT unread` (also when the
///    buffer is shorter than an HWRTDATA);
/// 3. `c3d: <n> words` and its `c3d[ i]:` word lines;
/// 4. with `c3d_pr`, `pr c3d: <n> words` and `pr c3d[ i]:` word lines
///    (pvr-cmd3d-decode.py reads them as one more `c3d` record);
/// 5. one `addr 0x<16 hex> <name>+0x<off>|unmapped` line per address.
pub fn fmt_pr_stall(
    w: &mut dyn Write,
    assert_bytes: Option<&[u8]>,
    hwrt_bytes: Option<&[u8]>,
    c3d: &[u32],
    c3d_pr: Option<&[u32]>,
    addrs: &[u64],
    ranges: &[(&str, u64, u64)],
) -> fmt::Result {
    match assert_bytes {
        None => writeln!(w, "render: stall: FW assert unread")?,
        Some(b) => match assert_buf(b) {
            Some(a) => {
                fmt_assert(w, &a)?;
                w.write_char('\n')?;
            }
            None => writeln!(w, "render: stall: FW assert none")?,
        },
    }
    match hwrt_bytes.and_then(hwrt_pr_state) {
        Some(s) => {
            fmt_hwrt_pr_state(w, &s)?;
            w.write_char('\n')?;
        }
        None => writeln!(w, "render: stall: HWRT unread")?,
    }
    cmd_section(w, "c3d", c3d)?;
    if let Some(pr) = c3d_pr {
        cmd_section(w, "pr c3d", pr)?;
    }
    for &a in addrs {
        write!(w, "render: stall: addr 0x{:016x} ", a)?;
        fmt_addr(w, name_addr(a, ranges))?;
        w.write_char('\n')?;
    }
    Ok(())
}

// ---- the completed kick's dump ------------------------------------------------------

/// One command of the kick with the partial render: `render: pr: <what>:
/// <n> words`, then its word lines in the form tools/cts/pvr-cmd3d-decode.py
/// parses (`render: pr: c3d[ 0]: ...`). `None`: the ring no longer holds it.
/// At most 11 lines for an 80-word command.
pub fn fmt_pr_cmd(w: &mut dyn Write, what: &str, words: Option<&[u32]>) -> fmt::Result {
    let Some(words) = words else {
        return writeln!(w, "{}{}: no longer in the client CCB", PR, what);
    };
    writeln!(w, "{}{}: {} words", PR, what, words.len())?;
    for n in 0..cmd_word_lines(words) {
        cmd_line(w, PR, "c3d", "[", words, n)?;
        w.write_char('\n')?;
    }
    Ok(())
}

/// The firmware's log groups by number (rgx_fwif_sf.h, RGXFW_LOG_SFGROUPLIST).
const SF_GROUPS: [&str; 20] = [
    "NULL", "MAIN", "CLEANUP", "CSW", "PM", "RTD", "SPM", "MTS", "BIF", "MISC", "POW", "HWR", "HWP", "RPM", "DMA",
    "DBG", "VZ", "SAFETY", "VERBOSE", "CUSTOMER",
];
const SF_MAIN: u32 = 1;
const SF_SPM: u32 = 6;

/// A trace entry's ID word (RGXFW_LOG_CREATESFID): message `id` of group
/// `gid` with `n` parameters.
const fn sfid(gid: u32, id: u32, n: u32) -> u32 {
    0x7000_0000 | n << 16 | (gid & 0xf) << 12 | (gid & 0x10) << 7 | id
}
const fn sf_valid(id: u32) -> bool {
    id & 0xfff0_0000 == 0x7000_0000
}
const fn sf_group(id: u32) -> u32 {
    (id >> 12) & 0xf | (id >> 7) & 0x10
}
const fn sf_params(id: u32) -> u32 {
    (id >> 16) & 0xf
}

const SF_KICK_TA: u32 = sfid(SF_MAIN, 119, 11);
const SF_KICK_3D: u32 = sfid(SF_MAIN, 120, 10);
/// The same two with the kick's ID as an additional first parameter.
const SF_KICK_TA_PIPELINE: u32 = sfid(SF_MAIN, 229, 12);
const SF_KICK_3D_PIPELINE: u32 = sfid(SF_MAIN, 230, 11);

/// The messages printed as text: the phases of a render and the partial
/// render's own. The strings are rgx_fwif_sf.h's but for those that
/// driver/src/pvr_fw_trace_decode.c words itself (MAIN 47/48, SPM 17-20):
/// tools/cts/pvr-fwtrace-pr.py reads that decoder's lines. Every other entry
/// is printed as that decoder prints an ID it does not know.
const SF_TEXT: [(u32, &str); 18] = [
    (sfid(SF_MAIN, 2, 2), "3D finished, HWRTData0State=%x, HWRTData1State=%x"),
    (sfid(SF_MAIN, 8, 0), "TA finished"),
    (sfid(SF_MAIN, 9, 0), "Restart TA after partial render"),
    (sfid(SF_MAIN, 10, 0), "Resume TA without partial render"),
    (sfid(SF_MAIN, 47, 0), "PR: no ZS buffer (store)"),
    (sfid(SF_MAIN, 48, 0), "PR: no ZS buffer (load)"),
    (
        SF_KICK_TA,
        "Kick TA: FWCtx 0x%08.8x @ %u, RTD 0x%08x, First kick:%u, Last kick:%u, CSW resume:%u. (PID:%u, prio:%d, frame:%u, ext:0x%08x, int:0x%08x)",
    ),
    (
        SF_KICK_3D,
        "Kick 3D: FWCtx 0x%08.8x @ %u, RTD 0x%08x, Partial render:%u, CSW resume:%u. (PID:%u, prio:%d, frame:%u, ext:0x%08x, int:0x%08x)",
    ),
    (
        SF_KICK_TA_PIPELINE,
        "Kick TA: Kick ID %u FWCtx 0x%08.8x @ %u, RTD 0x%08x, First kick:%u, Last kick:%u, CSW resume:%u. (PID:%u, prio:%d, frame:%u, ext:0x%08x, int:0x%08x)",
    ),
    (
        SF_KICK_3D_PIPELINE,
        "Kick 3D: Kick ID %u FWCtx 0x%08.8x @ %u, RTD 0x%08x, Partial render:%u, CSW resume:%u. (PID:%u, prio:%d, frame:%u, ext:0x%08x, int:0x%08x)",
    ),
    (sfid(SF_SPM, 1, 0), "Force Z-Load for partial render"),
    (sfid(SF_SPM, 2, 0), "Force Z-Store for partial render"),
    (sfid(SF_SPM, 7, 3), "OOM TA_cmd=0x%08x, U-FL 0x%08x, N-FL 0x%08x"),
    (sfid(SF_SPM, 11, 0), "Partial Render finished"),
    (sfid(SF_SPM, 17, 2), "PR ZStore address 0x%08x%08x"),
    (sfid(SF_SPM, 18, 2), "PR SStore address 0x%08x%08x"),
    (sfid(SF_SPM, 19, 2), "PR ZLoad address 0x%08x%08x"),
    (sfid(SF_SPM, 20, 2), "PR SLoad address 0x%08x%08x"),
];

/// Write `f`, a format of [`SF_TEXT`], with `args`: `%u`, `%d`, `%x`, and a
/// `%x` with a width, which is always eight digits there.
fn put_sf(w: &mut dyn Write, f: &str, args: &[u32]) -> fmt::Result {
    let mut args = args.iter().copied();
    let mut rest = f;
    while let Some(p) = rest.find('%') {
        w.write_str(&rest[..p])?;
        let spec = &rest[p + 1..];
        let n = spec.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(spec.len());
        let v = args.next().unwrap_or(0);
        match (spec.as_bytes().get(n), n) {
            (Some(b'u'), _) => write!(w, "{}", v)?,
            (Some(b'd'), _) => write!(w, "{}", v as i32)?,
            (Some(b'x'), 0) => write!(w, "{:x}", v)?,
            _ => write!(w, "{:08x}", v)?,
        }
        rest = spec.get(n + 1..).unwrap_or("");
    }
    w.write_str(rest)
}

/// The most parameters an entry has (a four-bit count).
const SF_MAX_PARAMS: usize = 15;

/// One entry of the firmware's trace ring.
#[derive(Clone, Copy, Debug)]
pub struct TraceEntry {
    pub id: u32,
    /// The entry's time stamp (48 bits).
    pub ts: u64,
    args: [u32; SF_MAX_PARAMS],
}

/// A phase of a kick that the firmware started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TraceKick {
    /// The command's `ui32ExtJobRef`: the kick's seq (`render.rs`, `ring_put`).
    pub seq: u32,
    pub geom: bool,
    pub partial: bool,
}

impl TraceEntry {
    fn args(&self) -> &[u32] {
        &self.args[..sf_params(self.id) as usize]
    }
    /// The phase start this entry records, if it is one.
    pub fn kick(&self) -> Option<TraceKick> {
        let a = &self.args;
        let (seq, geom, partial) = match self.id {
            SF_KICK_TA => (a[9], true, 0),
            SF_KICK_TA_PIPELINE => (a[10], true, 0),
            SF_KICK_3D => (a[8], false, a[3]),
            SF_KICK_3D_PIPELINE => (a[9], false, a[4]),
            _ => return None,
        };
        Some(TraceKick { seq, geom, partial: partial != 0 })
    }
    fn is_main_or_spm(&self) -> bool {
        matches!(sf_group(self.id), SF_MAIN | SF_SPM)
    }
}

/// `T0-<GROUP>> [<ts>] <message>`, driver/src/pvr_fw_trace_decode.c's line.
fn fmt_trace_entry(w: &mut dyn Write, e: &TraceEntry) -> fmt::Result {
    let group = SF_GROUPS.get(sf_group(e.id) as usize).copied().unwrap_or("?");
    write!(w, "T0-{}> [{}] ", group, e.ts)?;
    if let Some((_, f)) = SF_TEXT.iter().find(|t| t.0 == e.id) {
        return put_sf(w, f, e.args());
    }
    write!(w, "SFID=0x{:08x} ({} args):", e.id, e.args().len())?;
    e.args().iter().try_for_each(|v| write!(w, " 0x{:08x}", v))
}

/// The entries of a trace ring, oldest first: an ID word, a time stamp of
/// two words (high first), the parameters. The walk is
/// pvr_fw_trace_decode.c's: once round the ring from the trace pointer.
#[derive(Clone, Copy)]
pub struct FwTrace<R> {
    /// Reads word `i` of the ring (`i < dwords`).
    read: R,
    dwords: u32,
    start: u32,
    at: u32,
}

impl<R: Fn(u32) -> u32> FwTrace<R> {
    /// A ring of `dwords` words the firmware writes next at `pointer`.
    pub fn new(read: R, dwords: u32, pointer: u32) -> Self {
        FwTrace { read, dwords, start: if dwords == 0 { 0 } else { pointer % dwords }, at: 0 }
    }
    fn word(&self, i: u32) -> u32 {
        let i = self.at + i;
        if i < self.dwords {
            (self.read)((self.start + i) % self.dwords)
        } else {
            0
        }
    }
}

impl<R: Fn(u32) -> u32> Iterator for FwTrace<R> {
    type Item = TraceEntry;
    fn next(&mut self) -> Option<TraceEntry> {
        while self.at < self.dwords {
            let id = self.word(0);
            if !sf_valid(id) {
                self.at += 1;
                continue;
            }
            let ts = (u64::from(self.word(1)) << 32 | u64::from(self.word(2))) & 0xffff_ffff_ffff;
            let mut args = [0; SF_MAX_PARAMS];
            for (i, a) in args.iter_mut().enumerate().take(sf_params(id) as usize) {
                *a = self.word(3 + i as u32);
            }
            self.at += 3 + sf_params(id);
            return Some(TraceEntry { id, ts, args });
        }
        None
    }
}

/// The first kick, of those up to `last` (by distance: the numbers wrap),
/// whose partial render the trace shows ("Kick 3D ... Partial render:1").
pub fn trace_pr_kick(t: impl Iterator<Item = TraceEntry>, last: u32) -> Option<u32> {
    t.filter_map(|e| e.kick()).find(|k| k.partial && k.seq != 0 && last.wrapping_sub(k.seq) < 1 << 31).map(|k| k.seq)
}

/// The most trace entries [`fmt_trace`] prints.
pub const TRACE_ENTRIES_MAX: usize = 256;

/// The trace from the start of kick `seq` (its first "Kick TA") to the end,
/// or all the ring holds when that start has been overwritten. When that is
/// more than [`TRACE_ENTRIES_MAX`] entries, only the MAIN and SPM groups'
/// (the kicks and the partial render), and of those the last ones, so that
/// the final 3D's kick is always in it. One line says which, then one
/// `FWT| ` line an entry: at most `TRACE_ENTRIES_MAX + 1` lines.
pub fn fmt_trace<T: Iterator<Item = TraceEntry> + Clone>(w: &mut dyn Write, t: T, seq: u32) -> fmt::Result {
    let starts = |e: &TraceEntry| e.kick().is_some_and(|k| k.geom && k.seq == seq);
    let from = t.clone().position(|e| starts(&e));
    let t = t.skip(from.unwrap_or(0));
    let all = t.clone().count();
    let only_main_spm = all > TRACE_ENTRIES_MAX;
    let t = t.filter(move |e| !only_main_spm || e.is_main_or_spm());
    let kept = t.clone().count();
    let printed = kept.min(TRACE_ENTRIES_MAX);
    writeln!(
        w,
        "{}FW trace from {}: {} of {} entries{}",
        PR,
        if from.is_some() { "the kick's start" } else { "the oldest entry (the kick's start is not in the ring)" },
        printed,
        all,
        if only_main_spm { ", the last of MAIN and SPM" } else { "" }
    )?;
    // The firmware may write on meanwhile: `take` keeps the bound.
    for e in t.skip(kept - printed).take(printed) {
        w.write_str("FWT| ")?;
        fmt_trace_entry(w, &e)?;
        w.write_char('\n')?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(f: impl FnOnce(&mut String) -> fmt::Result) -> String {
        let mut s = String::new();
        f(&mut s).unwrap();
        s
    }

    fn put(b: &mut [u8], off: usize, v: u32) {
        b[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn file_info(path: &[u8], info: &[u8], line: u32) -> Vec<u8> {
        let mut b = vec![0u8; FILE_INFO_BUF_LINE_NUM + 4];
        b[FILE_INFO_BUF_PATH..FILE_INFO_BUF_PATH + path.len()].copy_from_slice(path);
        b[FILE_INFO_BUF_INFO..FILE_INFO_BUF_INFO + info.len()].copy_from_slice(info);
        put(&mut b, FILE_INFO_BUF_LINE_NUM, line);
        b
    }

    #[test]
    fn assert_present() {
        let b = file_info(b"rgxta3d.c", b"bad \xffstate", 1234);
        let a = assert_buf(&b).unwrap();
        assert_eq!(a, FwAssert { path: b"rgxta3d.c", info: b"bad \xffstate", line: 1234 });
        assert_eq!(out(|w| fmt_assert(w, &a)), "render: stall: FW assert rgxta3d.c:1234 bad ?state");
    }

    #[test]
    fn assert_absent_or_short() {
        assert_eq!(assert_buf(&file_info(b"", b"stale", 7)), None);
        assert_eq!(assert_buf(&[0u8; 8]), None);
    }

    fn hwrt(flags: u32) -> Vec<u8> {
        let mut b = vec![0u8; HWRTDATA_SIZE];
        put(&mut b, HWRTDATA_STATE, 3);
        put(&mut b, HWRTDATA_FLAGS, flags);
        put(&mut b, HWRTDATA_CLEANUP_SUBMITTED, 5);
        put(&mut b, HWRTDATA_CLEANUP_EXECUTED, 4);
        for i in 0..HWRTDATA_RTA_CTL_SIZE / 4 {
            put(&mut b, HWRTDATA_RTA_CTL + 4 * i, 0x100 + i as u32);
        }
        b
    }

    fn state(flags: u32) -> HwrtPrState {
        hwrt_pr_state(&hwrt(flags)).unwrap()
    }

    #[test]
    fn hwrt_pr_flag_set() {
        let s = state(HWRTDATA_HAS_LAST_TA | HWRTDATA_PARTIAL_RENDERED);
        assert!(s.has_last_ta() && s.partial_rendered());
        assert_eq!((s.state, s.cleanup_submitted, s.cleanup_executed), (3, 5, 4));
        assert_eq!(s.rta_ctl.len(), HWRTDATA_RTA_CTL_SIZE / 4);
        let line = out(|w| fmt_hwrt_pr_state(w, &s));
        assert!(line.starts_with(
            "render: stall: HWRT state=3 flags=0x0000000c HAS_LAST_TA PARTIAL_RENDERED cleanup submitted=5 executed=4 rta_ctl=00000100 00000101 "
        ));
        assert!(line.ends_with("00000107"));
    }

    #[test]
    fn hwrt_pr_flag_clear() {
        let s = state(0);
        assert!(!s.has_last_ta() && !s.partial_rendered());
        assert!(out(|w| fmt_hwrt_pr_state(w, &s)).contains("flags=0x00000000 cleanup"));
        let only_ta = state(HWRTDATA_HAS_LAST_TA);
        assert!(only_ta.has_last_ta() && !only_ta.partial_rendered());
    }

    #[test]
    fn hwrt_short_is_none() {
        assert_eq!(hwrt_pr_state(&hwrt(0)[..HWRTDATA_SIZE - 1]), None);
    }

    fn lines(f: fn(&mut String, &str, &[u32], usize) -> fmt::Result, label: &str, w: &[u32]) -> Vec<String> {
        (0..cmd_word_lines(w)).map(|n| out(|s| f(s, label, w, n))).collect()
    }

    #[test]
    fn cmd_words_lines_and_indices() {
        let w: Vec<u32> = (0..19).collect();
        let l = lines(|s, a, b, n| cmd_words(s, a, b, n), "c3d", &w);
        assert_eq!(l.len(), 3);
        assert_eq!(
            l[0],
            "render: stall: c3d dk[ 0]: 00000000 00000001 00000002 00000003 00000004 00000005 00000006 00000007"
        );
        assert!(l[1].starts_with("render: stall: c3d dk[ 8]: 00000008 "));
        assert_eq!(l[2], "render: stall: c3d dk[16]: 00000010 00000011 00000012");
        assert_eq!(cmd_word_lines(&[]), 0);
        // Past the last line nothing is written.
        assert_eq!(out(|s| cmd_words(s, "c3d", &w, 3)), "");
        assert_eq!(lines(|s, a, b, n| cmd_words(s, a, b, n), "c3d", &w[..16]).len(), 2);
    }

    #[test]
    fn cmd_words_decodable_form() {
        let w: Vec<u32> = (0..16).collect();
        let l = lines(|s, a, b, n| cmd_words_decodable(s, a, b, n), "c3d", &w);
        assert_eq!(
            l[1],
            "render: stall: c3d[ 8]: 00000008 00000009 0000000a 0000000b 0000000c 0000000d 0000000e 0000000f"
        );
    }

    const R: [(&str, u64, u64); 2] = [("fw_heap", 0x1000, 0x100), ("hwrt", 0x2000, 0x40)];

    #[test]
    fn addr_at_start_end_and_outside() {
        assert_eq!(name_addr(0x1000, &R), Some(("fw_heap", 0)));
        assert_eq!(name_addr(0x10ff, &R), Some(("fw_heap", 0xff)));
        assert_eq!(name_addr(0x1100, &R), None);
        assert_eq!(name_addr(0x2000 + 0x3f, &R), Some(("hwrt", 0x3f)));
        assert_eq!(name_addr(0xfff, &R), None);
        assert_eq!(name_addr(0, &R), None);
        assert_eq!(out(|w| fmt_addr(w, name_addr(0x2010, &R))), "hwrt+0x10");
        assert_eq!(out(|w| fmt_addr(w, name_addr(0xfff, &R))), "unmapped");
    }

    fn stall(a: Option<&[u8]>, h: Option<&[u8]>, c: &[u32], pr: Option<&[u32]>, addrs: &[u64]) -> String {
        out(|w| fmt_pr_stall(w, a, h, c, pr, addrs, &R))
    }

    #[test]
    fn stall_full_exact() {
        let a = file_info(b"rgxta3d.c", b"oom", 99);
        let h = hwrt(HWRTDATA_PARTIAL_RENDERED);
        let c: Vec<u32> = (0..9).collect();
        let pr = [0xdeadbeefu32, 1];
        let got = stall(Some(&a), Some(&h), &c, Some(&pr), &[0x1010, 0x5000]);
        let mut rta = String::new();
        for i in 0..RTA_CTL_WORDS {
            rta += &format!("{}{:08x}", if i == 0 { "" } else { " " }, 0x100 + i);
        }
        let want = format!(
            "render: stall: FW assert rgxta3d.c:99 oom\n\
             render: stall: HWRT state=3 flags=0x{:08x} PARTIAL_RENDERED cleanup submitted=5 executed=4 rta_ctl={}\n\
             render: stall: c3d: 9 words\n\
             render: stall: c3d[ 0]: 00000000 00000001 00000002 00000003 00000004 00000005 00000006 00000007\n\
             render: stall: c3d[ 8]: 00000008\n\
             render: stall: pr c3d: 2 words\n\
             render: stall: pr c3d[ 0]: deadbeef 00000001\n\
             render: stall: addr 0x0000000000001010 fw_heap+0x10\n\
             render: stall: addr 0x0000000000005000 unmapped\n",
            HWRTDATA_PARTIAL_RENDERED, rta
        );
        assert_eq!(got, want);
    }

    #[test]
    fn stall_missing_buffers() {
        let got = stall(None, None, &[7], None, &[]);
        assert_eq!(
            got,
            "render: stall: FW assert unread\nrender: stall: HWRT unread\n\
             render: stall: c3d: 1 words\nrender: stall: c3d[ 0]: 00000007\n"
        );
        // A short HWRT image reads as unread too; no c3d prints only the header.
        let h = hwrt(0);
        let got = stall(None, Some(&h[..HWRTDATA_SIZE - 1]), &[], None, &[]);
        assert_eq!(got, "render: stall: FW assert unread\nrender: stall: HWRT unread\nrender: stall: c3d: 0 words\n");
    }

    #[test]
    fn stall_empty_assert_and_unmapped_addr() {
        let a = file_info(b"", b"stale", 7);
        let got = stall(Some(&a), None, &[], Some(&[]), &[0xfff]);
        assert_eq!(
            got,
            "render: stall: FW assert none\nrender: stall: HWRT unread\nrender: stall: c3d: 0 words\n\
             render: stall: pr c3d: 0 words\nrender: stall: addr 0x0000000000000fff unmapped\n"
        );
    }

    /// The word lines match pvr-cmd3d-decode.py's LINE pattern: `c3d[` (also
    /// inside `pr c3d[`), the index, then exactly 8 hex words. The script
    /// ignores a short last line, so a full 80-word image is all full lines.
    #[test]
    fn stall_lines_match_decoder_shape() {
        let c: Vec<u32> = (0..80).collect();
        let got = stall(None, None, &c, Some(&c), &[]);
        let words: Vec<&str> = got.lines().filter(|l| l.contains("c3d[")).collect();
        assert_eq!(words.len(), 20);
        for (i, l) in words.iter().enumerate() {
            let rest = l.rsplit("c3d[").next().unwrap();
            let (idx, vals) = rest.split_once("]:").unwrap();
            assert_eq!(idx.trim().parse::<usize>().unwrap(), 8 * (i % 10));
            assert_eq!(vals.split_whitespace().count(), 8);
            assert!(vals.split_whitespace().all(|x| x.len() == 8));
        }
        assert!(got.lines().all(|l| l.starts_with("render: stall: ")));
    }

    // ---- the completed kick's dump

    /// The IDs, the parameter counts, the group names and the strings are
    /// the vendored header's; the six strings pvr_fw_trace_decode.c words
    /// itself are that file's.
    #[test]
    fn the_trace_messages_are_the_ddk_headers() {
        let h = include_str!("../../../../../third_party/ti-img-rogue-ddk-25.2/include/rgx_fwif_sf.h");
        // whitespace and continuation backslashes out: one line, one space
        let flat = h.replace('\\', " ").split_whitespace().collect::<Vec<_>>().join(" ");
        for (g, name) in SF_GROUPS.iter().enumerate() {
            let list = flat.split("RGXFW_LOG_SFGROUPLIST ").nth(1).unwrap();
            assert!(
                list.split("X(").nth(g + 1).unwrap().starts_with(&format!("RGXFW_GROUP_{name}, {name})")),
                "{name}"
            );
        }
        for (id, text) in SF_TEXT {
            let (g, n) = (SF_GROUPS[sf_group(id) as usize], id & 0x7ff);
            let at = flat.find(&format!("X({n}, RGXFW_GROUP_{g}, ")).unwrap_or_else(|| panic!("{g} {n}"));
            let entry = &flat[at..];
            let q: Vec<&str> = entry.splitn(3, '"').collect();
            let params: u32 = q[2].trim_start_matches(',').trim().split(')').next().unwrap().trim().parse().unwrap();
            assert_eq!(params, sf_params(id), "{g} {n}: {}", q[1]);
            match (g, n) {
                ("MAIN", 47 | 48) => assert!(text.starts_with("PR: no ZS buffer (")),
                ("SPM", 17..=20) => assert_eq!(text, format!("PR {}", q[1])),
                _ => assert_eq!(text, q[1], "{g} {n}"),
            }
        }
    }

    fn entry(id: u32, ts: u64, args: &[u32]) -> Vec<u32> {
        assert_eq!(args.len(), sf_params(id) as usize);
        [&[id, (ts >> 32) as u32, ts as u32], args].concat()
    }
    fn kick_ta(seq: u32) -> Vec<u32> {
        entry(SF_KICK_TA, 100, &[0x10, 0, 0x20, 1, 1, 0, 1, 0, 0, seq, 0])
    }
    fn kick_3d(seq: u32, pr: u32) -> Vec<u32> {
        entry(SF_KICK_3D, 101, &[0x10, 0, 0x20, pr, 0, 1, 0, 0, seq, 0])
    }
    fn trace(ring: &[u32], pointer: u32) -> FwTrace<impl Fn(u32) -> u32 + Clone + '_> {
        FwTrace::new(|i| ring[i as usize], ring.len() as u32, pointer)
    }

    /// An entry the ring's end cuts in two is read whole, with the ring's
    /// oldest entry first.
    #[test]
    fn a_wrapped_trace_is_read_from_its_oldest_entry() {
        let mut ring = [kick_ta(3), kick_3d(3, 1), kick_3d(3, 0)].concat();
        let n = ring.len() as u32;
        ring.rotate_right(20);
        let got: Vec<TraceKick> = trace(&ring, 20).filter_map(|e| e.kick()).collect();
        assert_eq!(got.len(), 3);
        assert!(got[0].geom && got[1].partial && !got[2].partial && got.iter().all(|k| k.seq == 3));
        assert_eq!(trace(&ring, 20 + n).count(), 3);
        assert_eq!(trace(&[], 7).count(), 0);
    }

    #[test]
    fn the_partial_renders_kick_is_the_one_its_3d_names() {
        let ring = [kick_ta(4), kick_3d(3, 0), kick_3d(4, 1), kick_3d(4, 0)].concat();
        assert_eq!(trace_pr_kick(trace(&ring, 0), 5), Some(4));
        assert_eq!(trace_pr_kick(trace(&ring, 0), 3), None, "no kick past the last one submitted");
        let wrapped = [kick_3d(u32::MAX, 1)].concat();
        assert_eq!(trace_pr_kick(trace(&wrapped, 0), 2), Some(u32::MAX), "a kick before the wrap");
        let none = [kick_ta(4), kick_3d(4, 0)].concat();
        assert_eq!(trace_pr_kick(trace(&none, 0), 5), None);
        // The form with a kick ID first.
        let p = [entry(SF_KICK_3D_PIPELINE, 1, &[9, 0x10, 0, 0x20, 1, 0, 1, 0, 0, 6, 0])].concat();
        assert_eq!(trace_pr_kick(trace(&p, 0), 6), Some(6));
    }

    #[test]
    fn the_trace_lines_are_the_c_decoders() {
        let ring = [
            kick_ta(1),
            kick_ta(2),
            entry(sfid(SF_SPM, 17, 2), 0xffff_0001_0000_0002, &[0x80, 0x1234]),
            entry(sfid(4, 9, 1), 5, &[7]),
            kick_3d(2, 1),
        ]
        .concat();
        assert_eq!(
            out(|w| fmt_trace(w, trace(&ring, 0), 2)),
            "render: pr: FW trace from the kick's start: 4 of 4 entries\n\
             FWT| T0-MAIN> [100] Kick TA: FWCtx 0x00000010 @ 0, RTD 0x00000020, First kick:1, Last kick:1, CSW resume:0. (PID:1, prio:0, frame:0, ext:0x00000002, int:0x00000000)\n\
             FWT| T0-SPM> [4294967298] PR ZStore address 0x0000008000001234\n\
             FWT| T0-PM> [5] SFID=0x70014009 (1 args): 0x00000007\n\
             FWT| T0-MAIN> [101] Kick 3D: FWCtx 0x00000010 @ 0, RTD 0x00000020, Partial render:1, CSW resume:0. (PID:1, prio:0, frame:0, ext:0x00000002, int:0x00000000)\n"
        );
    }

    /// The bound: a long trace keeps the MAIN and SPM lines, and of too many
    /// of those the last, so the final 3D's kick is always there.
    #[test]
    fn a_long_trace_is_bounded_and_keeps_the_final_3d() {
        let pm = entry(sfid(4, 9, 1), 5, &[7]);
        let ring = [kick_ta(2), kick_3d(2, 1), pm.repeat(TRACE_ENTRIES_MAX), kick_3d(2, 0)].concat();
        let got = out(|w| fmt_trace(w, trace(&ring, 0), 2));
        let head = format!("3 of {} entries, the last of MAIN and SPM\n", TRACE_ENTRIES_MAX + 3);
        assert!(got.lines().count() == 4 && got.contains(&head), "{got}");

        let fin = entry(sfid(SF_MAIN, 8, 0), 6, &[]);
        let ring = [kick_ta(2), fin.repeat(2 * TRACE_ENTRIES_MAX), kick_3d(2, 0)].concat();
        let got = out(|w| fmt_trace(w, trace(&ring, 0), 2));
        assert_eq!(got.lines().count(), TRACE_ENTRIES_MAX + 1);
        assert!(got.lines().last().unwrap().contains("Kick 3D: "), "{got}");

        // The start overwritten: from the oldest entry.
        let got = out(|w| fmt_trace(w, trace(&kick_3d(2, 0), 0), 2));
        assert!(got.starts_with("render: pr: FW trace from the oldest entry"), "{got}");
        assert_eq!(got.lines().count(), 2);
    }
}
