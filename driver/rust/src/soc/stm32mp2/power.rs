// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Turning the STM32MP257F's GPU on and off from the non-secure side: two
//! SCMI requests to OP-TEE, then the RCC gate and reset ([`super::rcc`]),
//! then a wait for the GPU's idle. Plan #322, issues #7 and #1281.
//!
//! The order is galcore's, not etnaviv's (docs/notes/pre-study-stm32mp257f-dk.md
//! section 4 and "The etnaviv panic and what our image avoids"):
//! 1. PERFORMANCE (0x13), domain 1: PROTOCOL_VERSION, LEVEL_GET (the current
//!    level, read before any is set), LEVEL_SET, LEVEL_GET to read it back.
//!    OP-TEE refuses a level change while the GPU's supply is on
//!    (`stm32_gpu_opp.c:50-58`), so the level comes before the domain.
//! 2. POWER (0x11), domain 0 (`PD_SCMI_GPU`): PROTOCOL_VERSION,
//!    POWER_STATE_SET on, POWER_STATE_GET to read it back.
//! 3. `RCC_GPUCFGR`: read at entry, gate on, reset asserted and read, reset
//!    released, then read until the reset bit clears (at most
//!    [`rcc::RELEASE_READS`]; one read showed it still set on the board).
//! 4. `HI_IDLE_STATE` (0x004) through the caller's register read, at most
//!    [`Config::idle_reads`] times.
//!
//! Power-down is the reverse: reset asserted, gate off, then POWER
//! (PROTOCOL_VERSION, POWER_STATE_GET, and only if the domain is on
//! POWER_STATE_SET off and POWER_STATE_GET; [`power_down`] says why). The performance
//! level is left as it is: nothing was changed there that needs undoing
//! (with [`Level::Current`]), and a later power-up sets it again.
//!
//! Every SCMI message, request and reply, goes to the [`Log`] sink as one
//! line of hex bytes, the request before it is sent, so a panic on the
//! secure side leaves the last request on the console. Any failure of an
//! SCMI step (transport, non-zero status, a reply whose header is not the
//! request's, a short reply, an unexpected version or read-back) stops the
//! sequence at once with a typed [`Error`]: no RCC write follows it, and the
//! GPU is left as the failed step found it. Nothing here touches a clock
//! rate, a PLL or `CK_SCMI_PLL3`, and nothing reads the GPU at or above
//! [`REG_WINDOW`].
//!
//! The token is [`TOKEN`] on every message: one channel, one message in
//! flight, and the reference vectors (tools/testdata/optee-scmi) use it.

use super::rcc::{self, GpuRcc};
use crate::firmware::scmi::{self, Transport, MAX_MSG};
use crate::mmio::Mmio;

/// The GPU's performance domain (#1281, `stm32mp255.dtsi:176`).
pub const PERF_DOMAIN: u32 = 1;
/// The GPU's power domain, `PD_SCMI_GPU` (`st,stm32mp25-power.h:9`).
pub const POWER_DOMAIN: u32 = 0;
/// The SCMI channel: OP-TEE's mailbox 0, agent 1, the only one on the
/// pseudo-TA's message transport and the only one with performance domains
/// (`scmi_server_scpfw.c:482`, `:504-509`; `config_all.c:603`). Channel 1
/// is the Cortex-M33's SMT mailbox: a message for it asserts in a debug
/// OP-TEE (`mod_optee_mbx.c:88-89`), and in a release one is handed to the
/// wrong transport.
pub const SCMI_CHANNEL: u32 = 0;
/// The token of every message.
pub const TOKEN: u16 = 1;
/// The protocol major version both protocols must report (SCP-firmware's
/// 0x20000 for power domain and performance, `scmi_vectors.py`'s sources).
pub const VERSION_MAJOR: u32 = 2;

/// `VIVS_HI_IDLE_STATE` (`gpu/vivante/regs.rs`), the only GPU register read.
pub const IDLE_STATE: usize = 0x004;
/// Idle when every module but `AXI_LP` (bit 31) reports idle, as
/// `gpu::vivante::hw`'s reset checks it.
pub const IDLE_MASK: u32 = 0x7fff_ffff;
/// The GPU's register window (#1281: size 0x800); never read at or above it.
pub const REG_WINDOW: usize = 0x800;
const _: () = assert!(IDLE_STATE < REG_WINDOW);

/// The performance level to set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Set the level LEVEL_GET just read (galcore sets none of its own).
    Current,
    /// Set this level, in the firmware's unit (Hz on the DK).
    Fixed(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub perf_domain: u32,
    pub power_domain: u32,
    pub level: Level,
    /// The most reads of `HI_IDLE_STATE` before [`Error::IdleTimeout`].
    pub idle_reads: u32,
}

impl Config {
    /// The STM32MP257F-DK.
    pub const DK: Config =
        Config { perf_domain: PERF_DOMAIN, power_domain: POWER_DOMAIN, level: Level::Current, idle_reads: 1000 };
}

/// One line per SCMI message (and one per RCC read back and idle result).
pub trait Log {
    fn line(&mut self, s: &str);
}

/// The SCMI step a failure happened in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    PerfVersion,
    PerfLevelGet,
    PerfLevelSet,
    PerfLevelCheck,
    PowerVersion,
    PowerOn,
    PowerOnCheck,
    PowerOff,
    PowerOffCheck,
}

/// A non-zero SCMI status (DEN0056 table 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    NotSupported,
    InvalidParameters,
    Denied,
    NotFound,
    OutOfRange,
    Busy,
    CommsError,
    GenericError,
    HardwareError,
    ProtocolError,
    Other(i32),
}

impl Status {
    pub fn from_code(code: i32) -> Status {
        match code {
            scmi::STATUS_NOT_SUPPORTED => Status::NotSupported,
            scmi::STATUS_INVALID_PARAMETERS => Status::InvalidParameters,
            scmi::STATUS_DENIED => Status::Denied,
            scmi::STATUS_NOT_FOUND => Status::NotFound,
            scmi::STATUS_OUT_OF_RANGE => Status::OutOfRange,
            scmi::STATUS_BUSY => Status::Busy,
            scmi::STATUS_COMMS_ERROR => Status::CommsError,
            scmi::STATUS_GENERIC_ERROR => Status::GenericError,
            scmi::STATUS_HARDWARE_ERROR => Status::HardwareError,
            scmi::STATUS_PROTOCOL_ERROR => Status::ProtocolError,
            c => Status::Other(c),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The transport failed with its own code.
    Transport { step: Step, code: i32 },
    /// The agent answered with a non-zero status.
    Refused { step: Step, status: Status },
    /// The reply's header is not the request's.
    Echo { step: Step, sent: u32, got: u32 },
    /// The reply is shorter than header, status and the values asked for, or
    /// longer than [`MAX_MSG`].
    Length { step: Step, len: usize },
    /// PROTOCOL_VERSION's major is not [`VERSION_MAJOR`].
    Version { step: Step, version: u32 },
    /// LEVEL_GET or POWER_STATE_GET does not read back what was set.
    Readback { step: Step, want: u32, got: u32 },
    /// `RCC_GPUCFGR` read back with the gate off or the reset held.
    Rcc { raw: u32 },
    /// `HI_IDLE_STATE` was not idle in `reads` reads; `last` the last value.
    IdleTimeout { reads: u32, last: u32 },
}

/// What a power-up found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Up {
    /// The level LEVEL_GET read before any was set.
    pub level_before: u32,
    /// The level set and read back.
    pub level: u32,
    /// `RCC_GPUCFGR` after the reset was released.
    pub rcc: u32,
    /// The idle `HI_IDLE_STATE` and the reads it took.
    pub idle: u32,
    pub idle_reads: u32,
}

/// A line buffer: a prefix and up to [`MAX_MSG`] bytes in hex.
struct Line {
    buf: [u8; 16 + 2 * MAX_MSG],
    n: usize,
}

impl Line {
    fn new() -> Line {
        Line { buf: [0; 16 + 2 * MAX_MSG], n: 0 }
    }
    fn as_str(&self) -> &str {
        // Only ASCII is ever written.
        core::str::from_utf8(&self.buf[..self.n]).unwrap_or("")
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        let end = (self.n + b.len()).min(self.buf.len());
        self.buf[self.n..end].copy_from_slice(&b[..end - self.n]);
        self.n = end;
        Ok(())
    }
}

fn log_fmt<L: Log>(log: &mut L, args: core::fmt::Arguments) {
    let mut l = Line::new();
    let _ = core::fmt::Write::write_fmt(&mut l, args);
    log.line(l.as_str());
}

fn log_hex<L: Log>(log: &mut L, prefix: &str, bytes: &[u8]) {
    let mut l = Line::new();
    let _ = core::fmt::Write::write_str(&mut l, prefix);
    for b in bytes {
        let _ = core::fmt::Write::write_fmt(&mut l, format_args!("{:02x}", b));
    }
    log.line(l.as_str());
}

/// One command with [`TOKEN`]; `want` return values at least on success.
/// Logs `scmi > <request>` before the transfer and `scmi < <reply>` (or
/// `scmi ! transport <code>`) after it.
fn call<T: Transport, L: Log>(
    t: &mut T,
    log: &mut L,
    step: Step,
    proto: u8,
    msg: u8,
    words: &[u32],
    want: usize,
) -> Result<[u32; 4], Error> {
    let hdr = scmi::header(proto, msg, TOKEN);
    let mut tx = [0u8; MAX_MSG];
    // At most three payload words: always fits.
    let len = scmi::encode(&mut tx, hdr, words).map_err(|_| Error::Length { step, len: 0 })?;
    log_hex(log, "scmi > ", &tx[..len]);
    let mut rx = [0u8; MAX_MSG];
    let got = match t.transfer(&tx[..len], &mut rx) {
        Ok(n) => n,
        Err(code) => {
            log_fmt(log, format_args!("scmi ! transport {}", code));
            return Err(Error::Transport { step, code });
        }
    };
    log_hex(log, "scmi < ", &rx[..got.min(MAX_MSG)]);
    if !(4..=MAX_MSG).contains(&got) {
        return Err(Error::Length { step, len: got });
    }
    let echo = scmi::word(&rx, 0);
    if echo != hdr {
        return Err(Error::Echo { step, sent: hdr, got: echo });
    }
    if got < 8 {
        return Err(Error::Length { step, len: got });
    }
    let status = scmi::word(&rx, 1) as i32;
    if status != scmi::STATUS_SUCCESS {
        return Err(Error::Refused { step, status: Status::from_code(status) });
    }
    if (got - 8) / 4 < want {
        return Err(Error::Length { step, len: got });
    }
    let mut v = [0u32; 4];
    for (i, w) in v.iter_mut().enumerate().take(want) {
        *w = scmi::word(&rx, 2 + i);
    }
    Ok(v)
}

fn check_version<T: Transport, L: Log>(t: &mut T, log: &mut L, step: Step, proto: u8) -> Result<(), Error> {
    let version = call(t, log, step, proto, scmi::PROTOCOL_VERSION, &[], 1)?[0];
    if version >> 16 != VERSION_MAJOR {
        return Err(Error::Version { step, version });
    }
    Ok(())
}

/// POWER: version, POWER_STATE_SET `state`, POWER_STATE_GET equal to it.
fn power_state<T: Transport, L: Log>(
    t: &mut T,
    log: &mut L,
    domain: u32,
    state: u32,
    set: Step,
    check: Step,
) -> Result<(), Error> {
    check_version(t, log, Step::PowerVersion, scmi::PROTO_POWER)?;
    call(t, log, set, scmi::PROTO_POWER, scmi::POWER_STATE_SET, &[0, domain, state], 0)?;
    let got = call(t, log, check, scmi::PROTO_POWER, scmi::POWER_STATE_GET, &[domain], 1)?[0];
    if got != state {
        return Err(Error::Readback { step: check, want: state, got });
    }
    Ok(())
}

/// Power the GPU up: the performance level, power domain 0, the RCC gate and
/// reset, then idle (the module documentation has the order). `gpu_read`
/// reads a GPU register at an offset below [`REG_WINDOW`]; only
/// [`IDLE_STATE`] is asked for.
pub fn power_up<T: Transport, M: Mmio, L: Log, R: FnMut(usize) -> u32>(
    scmi: &mut T,
    rcc: &GpuRcc<M>,
    mut gpu_read: R,
    log: &mut L,
    cfg: &Config,
) -> Result<Up, Error> {
    let d = cfg.perf_domain;
    check_version(scmi, log, Step::PerfVersion, scmi::PROTO_PERF)?;
    let level_before = call(scmi, log, Step::PerfLevelGet, scmi::PROTO_PERF, scmi::PERF_LEVEL_GET, &[d], 1)?[0];
    let level = match cfg.level {
        Level::Current => level_before,
        Level::Fixed(l) => l,
    };
    call(scmi, log, Step::PerfLevelSet, scmi::PROTO_PERF, scmi::PERF_LEVEL_SET, &[d, level], 0)?;
    let got = call(scmi, log, Step::PerfLevelCheck, scmi::PROTO_PERF, scmi::PERF_LEVEL_GET, &[d], 1)?[0];
    if got != level {
        return Err(Error::Readback { step: Step::PerfLevelCheck, want: level, got });
    }
    power_state(scmi, log, cfg.power_domain, scmi::POWER_ON, Step::PowerOn, Step::PowerOnCheck)?;

    log_fmt(log, format_args!("rcc gpucfgr 0x{:08x} at entry", rcc.status().raw));
    rcc.enable_clock();
    rcc.assert_reset();
    log_fmt(log, format_args!("rcc gpucfgr 0x{:08x} (reset held)", rcc.status().raw));
    rcc.deassert_reset();
    let (s, reads) = rcc.wait_reset_released(rcc::RELEASE_READS);
    log_fmt(log, format_args!("rcc gpucfgr 0x{:08x}", s.raw));
    let how = if s.reset_asserted() { "still held" } else { "released" };
    log_fmt(log, format_args!("rcc reset {} after {} reads", how, reads));
    if !s.clock_enabled() || s.reset_asserted() {
        return Err(Error::Rcc { raw: s.raw });
    }

    let mut last = 0;
    for i in 1..=cfg.idle_reads {
        last = gpu_read(IDLE_STATE);
        if last & IDLE_MASK == IDLE_MASK {
            log_fmt(log, format_args!("gpu idle 0x{:08x} after {} reads", last, i));
            return Ok(Up { level_before, level, rcc: s.raw, idle: last, idle_reads: i });
        }
    }
    log_fmt(log, format_args!("gpu not idle 0x{:08x} after {} reads", last, cfg.idle_reads));
    Err(Error::IdleTimeout { reads: cfg.idle_reads, last })
}

/// Power the GPU down: reset asserted, gate off, then power domain 0 read
/// and, only when it is on, switched off and read back. The performance
/// level is not touched.
///
/// The read first: after an ON that failed in the driver (a regulator or
/// PLL3 error, GENERIC_ERROR), SCP-firmware's power-domain module keeps ON as
/// the requested state while ST's GPU driver still holds OFF
/// (`mod_power_domain.c:866`, `mod_stm32_pd.c:63-65`, `:109-117`). An OFF
/// then reaches the driver, which returns without reporting a transition, so
/// no reply is ever sent: the channel stays locked (`mod_optee_mbx.c:93`,
/// `mod_msg_smt.c:294-296`) and the next SCMI request of any agent sleeps for
/// ever under the server's lock (`arch_main.c:96`). POWER_STATE_GET answers
/// the domain's current state (`mod_power_domain.c:1021`), OFF in that case.
pub fn power_down<T: Transport, M: Mmio, L: Log>(
    scmi: &mut T,
    rcc: &GpuRcc<M>,
    log: &mut L,
    cfg: &Config,
) -> Result<(), Error> {
    rcc.assert_reset();
    rcc.disable_clock();
    log_fmt(log, format_args!("rcc gpucfgr 0x{:08x}", rcc.status().raw));
    check_version(scmi, log, Step::PowerVersion, scmi::PROTO_POWER)?;
    let d = cfg.power_domain;
    let now = call(scmi, log, Step::PowerOffCheck, scmi::PROTO_POWER, scmi::POWER_STATE_GET, &[d], 1)?[0];
    if now == scmi::POWER_OFF {
        log_fmt(log, format_args!("power domain {} already off", d));
        return Ok(());
    }
    call(scmi, log, Step::PowerOff, scmi::PROTO_POWER, scmi::POWER_STATE_SET, &[0, d, scmi::POWER_OFF], 0)?;
    let got = call(scmi, log, Step::PowerOffCheck, scmi::PROTO_POWER, scmi::POWER_STATE_GET, &[d], 1)?[0];
    if got != scmi::POWER_OFF {
        return Err(Error::Readback { step: Step::PowerOffCheck, want: scmi::POWER_OFF, got });
    }
    Ok(())
}

/// What [`fw_state`] read of the firmware's GPU state; `None` where the query
/// failed (its line says why).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FwState {
    /// POWER_STATE_GET of the power domain ([`scmi::POWER_ON`] or
    /// [`scmi::POWER_OFF`]).
    pub pd_state: Option<u32>,
    /// PERFORMANCE_LEVEL_GET of the performance domain.
    pub level: Option<u32>,
    /// PERFORMANCE_LIMITS_GET: (maximum, minimum).
    pub limits: Option<(u32, u32)>,
    /// PERFORMANCE_DOMAIN_ATTRIBUTES' sustained frequency, kHz.
    pub sustained_khz: Option<u32>,
    /// The levels PERFORMANCE_DESCRIBE_LEVELS listed.
    pub levels: u32,
    /// VOLTAGE_LEVEL_GET of the first voltage domain whose name has "gpu".
    pub vgpu_uv: Option<i32>,
    /// CLOCK_RATE_GET of the first clock whose name has "gpu".
    pub gpu_clock_hz: Option<u64>,
    /// Queries sent, and those that failed.
    pub queries: u32,
    pub failed: u32,
}

/// Most voltage domains, clocks and performance levels [`fw_state`] walks.
pub const FW_MAX_VOLTAGE_DOMAINS: u32 = 64;
pub const FW_MAX_CLOCKS: u32 = 256;
pub const FW_MAX_LEVELS: u32 = 32;

/// The return values of a query: the words after the status.
struct Values {
    w: [u32; (MAX_MSG - 8) / 4],
    n: usize,
}

impl Values {
    fn get(&self, i: usize) -> u32 {
        if i < self.n {
            self.w[i]
        } else {
            0
        }
    }

    /// Four words from `first` as a NUL-padded name, printable ASCII only.
    fn name(&self, first: usize) -> Name {
        let mut n = Name { b: [0; scmi::NAME_LEN], len: 0 };
        for i in 0..scmi::NAME_LEN {
            let c = self.get(first + i / 4).to_le_bytes()[i % 4];
            if c == 0 {
                break;
            }
            n.b[i] = if c.is_ascii_graphic() { c } else { b'?' };
            n.len = i + 1;
        }
        n
    }
}

/// A domain or clock name as [`Values::name`] read it.
struct Name {
    b: [u8; scmi::NAME_LEN],
    len: usize,
}

impl Name {
    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.b[..self.len]).unwrap_or("?")
    }
    /// Whether the name has `needle` (lower case ASCII), ignoring case.
    fn has(&self, needle: &str) -> bool {
        let n = needle.as_bytes();
        n.len() <= self.len && self.b[..self.len].windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
    }
}

/// One read-only query with [`TOKEN`], logged as [`call`] logs it; on any
/// failure one line `fw ! <what>: <why>` and `None`.
fn query<T: Transport, L: Log>(
    t: &mut T,
    log: &mut L,
    st: &mut FwState,
    what: &str,
    (proto, msg): (u8, u8),
    words: &[u32],
    want: usize,
) -> Option<Values> {
    st.queries += 1;
    let hdr = scmi::header(proto, msg, TOKEN);
    let mut tx = [0u8; MAX_MSG];
    let len = scmi::encode(&mut tx, hdr, words).ok()?;
    log_hex(log, "scmi > ", &tx[..len]);
    let mut rx = [0u8; MAX_MSG];
    let why = match t.transfer(&tx[..len], &mut rx) {
        Err(code) => Some(("transport", code)),
        Ok(got) => {
            log_hex(log, "scmi < ", &rx[..got.min(MAX_MSG)]);
            if !(8..=MAX_MSG).contains(&got) {
                Some(("length", got as i32))
            } else if scmi::word(&rx, 0) != hdr {
                Some(("echo", scmi::word(&rx, 0) as i32))
            } else if scmi::word(&rx, 1) as i32 != scmi::STATUS_SUCCESS {
                Some(("status", scmi::word(&rx, 1) as i32))
            } else if (got - 8) / 4 < want {
                Some(("length", got as i32))
            } else {
                let mut v = Values { w: [0; (MAX_MSG - 8) / 4], n: (got - 8) / 4 };
                for (i, w) in v.w.iter_mut().enumerate().take(v.n) {
                    *w = scmi::word(&rx, 2 + i);
                }
                return Some(v);
            }
        }
    };
    st.failed += 1;
    if let Some((kind, code)) = why {
        log_fmt(log, format_args!("fw ! {}: {} {}", what, kind, code));
    }
    None
}

/// Read, and change nothing of, what the firmware holds for the GPU: the
/// power domain's state, the performance domain (PROTOCOL_ATTRIBUTES,
/// DOMAIN_ATTRIBUTES, DESCRIBE_LEVELS, LIMITS_GET, LEVEL_GET), every voltage
/// domain's name, CONFIG_GET and LEVEL_GET, and the name of every clock with
/// CLOCK_RATE_GET of those named like the GPU or PLL3. Only read messages
/// are sent (no `*_SET`, no POWER_STATE_SET), only to the GPU's power and
/// performance domains, and every failure is a line, never a stop: a probe
/// reads all it can. One `fw ...` line per finding beside the `scmi >` /
/// `scmi <` lines.
pub fn fw_state<T: Transport, L: Log>(t: &mut T, log: &mut L, cfg: &Config) -> FwState {
    let mut st = FwState::default();
    let (pd, d) = (cfg.power_domain, cfg.perf_domain);

    if let Some(v) = query(t, log, &mut st, "power state", (scmi::PROTO_POWER, scmi::POWER_STATE_GET), &[pd], 1) {
        let s = v.get(0);
        let what = match s {
            scmi::POWER_ON => "on",
            scmi::POWER_OFF => "off",
            _ => "other",
        };
        log_fmt(log, format_args!("fw power-domain {} state 0x{:08x} ({})", pd, s, what));
        st.pd_state = Some(s);
    }

    let mut perf_major = VERSION_MAJOR;
    if let Some(v) = query(t, log, &mut st, "perf version", (scmi::PROTO_PERF, scmi::PROTOCOL_VERSION), &[], 1) {
        perf_major = v.get(0) >> 16;
        log_fmt(log, format_args!("fw perf version 0x{:08x}", v.get(0)));
    }
    if let Some(v) = query(t, log, &mut st, "perf attributes", (scmi::PROTO_PERF, scmi::PROTOCOL_ATTRIBUTES), &[], 1) {
        log_fmt(
            log,
            format_args!(
                "fw perf attributes 0x{:08x} domains {} stats 0x{:08x}{:08x}+{}",
                v.get(0),
                v.get(0) & 0xffff,
                v.get(2),
                v.get(1),
                v.get(3)
            ),
        );
    }
    if let Some(v) =
        query(t, log, &mut st, "perf domain attributes", (scmi::PROTO_PERF, scmi::PERF_DOMAIN_ATTRIBUTES), &[d], 8)
    {
        log_fmt(
            log,
            format_args!(
                "fw perf domain {} attributes 0x{:08x} rate-limit-us {} sustained-khz {} sustained-level {} name {}",
                d,
                v.get(0),
                v.get(1) & 0xfffff,
                v.get(2),
                v.get(3),
                v.name(4).as_str()
            ),
        );
        st.sustained_khz = Some(v.get(2));
    }
    // DESCRIBE_LEVELS (DEN0056 4.5.3.5): count in bits 11:0, remaining in
    // 31:16, then per level value, power cost, latency (and, from version
    // 4.0, the indicative frequency).
    let per = if perf_major >= 4 { 4 } else { 3 };
    let mut index = 0u32;
    while index < FW_MAX_LEVELS {
        let Some(v) =
            query(t, log, &mut st, "perf levels", (scmi::PROTO_PERF, scmi::PERF_DESCRIBE_LEVELS), &[d, index], 1)
        else {
            break;
        };
        let (count, remaining) = (v.get(0) & 0xfff, v.get(0) >> 16);
        let fits = ((v.n - 1) / per) as u32;
        let count = count.min(fits);
        for i in 0..count as usize {
            log_fmt(
                log,
                format_args!(
                    "fw perf domain {} level[{}] {} cost {} latency-us {}",
                    d,
                    index + i as u32,
                    v.get(1 + per * i),
                    v.get(2 + per * i),
                    v.get(3 + per * i) & 0xffff
                ),
            );
        }
        index += count;
        if count == 0 || remaining == 0 {
            break;
        }
    }
    st.levels = index;
    if let Some(v) = query(t, log, &mut st, "perf limits", (scmi::PROTO_PERF, scmi::PERF_LIMITS_GET), &[d], 2) {
        log_fmt(log, format_args!("fw perf domain {} limits max {} min {}", d, v.get(0), v.get(1)));
        st.limits = Some((v.get(0), v.get(1)));
    }
    if let Some(v) = query(t, log, &mut st, "perf level", (scmi::PROTO_PERF, scmi::PERF_LEVEL_GET), &[d], 1) {
        log_fmt(log, format_args!("fw perf domain {} level {}", d, v.get(0)));
        st.level = Some(v.get(0));
    }

    let mut nvolt = 0;
    if let Some(v) =
        query(t, log, &mut st, "voltage attributes", (scmi::PROTO_VOLTAGE, scmi::PROTOCOL_ATTRIBUTES), &[], 1)
    {
        nvolt = (v.get(0) & 0xffff).min(FW_MAX_VOLTAGE_DOMAINS);
        log_fmt(log, format_args!("fw voltage domains {}", v.get(0) & 0xffff));
    }
    for vd in 0..nvolt {
        let Some(a) = query(
            t,
            log,
            &mut st,
            "voltage domain attributes",
            (scmi::PROTO_VOLTAGE, scmi::VOLTAGE_DOMAIN_ATTRIBUTES),
            &[vd],
            5,
        ) else {
            continue;
        };
        let name = a.name(1);
        let config =
            query(t, log, &mut st, "voltage config", (scmi::PROTO_VOLTAGE, scmi::VOLTAGE_CONFIG_GET), &[vd], 1)
                .map(|v| v.get(0) & 0xf);
        let level = query(t, log, &mut st, "voltage level", (scmi::PROTO_VOLTAGE, scmi::VOLTAGE_LEVEL_GET), &[vd], 1)
            .map(|v| v.get(0) as i32);
        let mut l = Line::new();
        let _ = core::fmt::Write::write_fmt(&mut l, format_args!("fw voltage domain {} {}", vd, name.as_str()));
        let _ = match config {
            Some(c) => core::fmt::Write::write_fmt(&mut l, format_args!(" config 0x{:x}", c)),
            None => core::fmt::Write::write_str(&mut l, " config n/a"),
        };
        let _ = match level {
            Some(uv) => core::fmt::Write::write_fmt(&mut l, format_args!(" level {} uV", uv)),
            None => core::fmt::Write::write_str(&mut l, " level n/a"),
        };
        log.line(l.as_str());
        if st.vgpu_uv.is_none() && name.has("gpu") {
            st.vgpu_uv = level;
        }
    }

    let mut nclk = 0;
    if let Some(v) = query(t, log, &mut st, "clock attributes", (scmi::PROTO_CLOCK, scmi::PROTOCOL_ATTRIBUTES), &[], 1)
    {
        nclk = (v.get(0) & 0xffff).min(FW_MAX_CLOCKS);
        log_fmt(log, format_args!("fw clocks {}", v.get(0) & 0xffff));
    }
    for c in 0..nclk {
        let Some(a) = query(t, log, &mut st, "clock attributes", (scmi::PROTO_CLOCK, scmi::CLOCK_ATTRIBUTES), &[c], 5)
        else {
            continue;
        };
        let name = a.name(1);
        if !(name.has("gpu") || name.has("pll3")) {
            continue;
        }
        let on = a.get(0) & 1 != 0;
        match query(t, log, &mut st, "clock rate", (scmi::PROTO_CLOCK, scmi::CLOCK_RATE_GET), &[c], 2) {
            Some(r) => {
                let hz = r.get(0) as u64 | (r.get(1) as u64) << 32;
                log_fmt(log, format_args!("fw clock {} {} enabled {} rate {} Hz", c, name.as_str(), on as u8, hz));
                if st.gpu_clock_hz.is_none() && name.has("gpu") {
                    st.gpu_clock_hz = Some(hz);
                }
            }
            None => log_fmt(log, format_args!("fw clock {} {} enabled {} rate n/a", c, name.as_str(), on as u8)),
        }
    }
    log_fmt(log, format_args!("fw queries {} failed {}", st.queries, st.failed));
    st
}

/// The performance domain's levels, as DESCRIBE_LEVELS lists them, into
/// `out` in the firmware's order (at most `out.len()` of them and
/// [`FW_MAX_LEVELS`]); the number written. Read-only: PROTOCOL_VERSION (for
/// the entry size, as [`fw_state`] reads it) and DESCRIBE_LEVELS, nothing
/// else. A failed query is a `fw ! ...` line and ends the walk with what was
/// read; the last line is `levels <n>: <level> ...` (Hz on the DK). For the mp2_bootstate
/// probe's sweep (CONFIG_YAKOGL_STM32MP2_BOOTSTATE_SWEEP), which sets each
/// level in turn; kept below everything an image without it compiles.
pub fn describe_levels<T: Transport, L: Log>(t: &mut T, log: &mut L, cfg: &Config, out: &mut [u32]) -> usize {
    let mut st = FwState::default();
    let d = cfg.perf_domain;
    let max = out.len().min(FW_MAX_LEVELS as usize);
    let mut perf_major = VERSION_MAJOR;
    if let Some(v) = query(t, log, &mut st, "perf version", (scmi::PROTO_PERF, scmi::PROTOCOL_VERSION), &[], 1) {
        perf_major = v.get(0) >> 16;
    }
    let per = if perf_major >= 4 { 4 } else { 3 };
    let mut n = 0usize;
    while n < max {
        let Some(v) =
            query(t, log, &mut st, "perf levels", (scmi::PROTO_PERF, scmi::PERF_DESCRIBE_LEVELS), &[d, n as u32], 1)
        else {
            break;
        };
        let (count, remaining) = ((v.get(0) & 0xfff) as usize, v.get(0) >> 16);
        let count = count.min((v.n - 1) / per).min(max - n);
        for i in 0..count {
            out[n + i] = v.get(1 + per * i);
        }
        n += count;
        if count == 0 || remaining == 0 {
            break;
        }
    }
    let mut l = Line::new();
    let _ = core::fmt::Write::write_fmt(&mut l, format_args!("levels {}:", n));
    for level in &out[..n] {
        let _ = core::fmt::Write::write_fmt(&mut l, format_args!(" {}", level));
    }
    log.line(l.as_str());
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::soc::stm32mp2::rcc;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    const VECTORS: &str = include_str!("../../../../../tools/testdata/optee-scmi/scmi_msgs.txt");

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    fn vectors() -> HashMap<&'static str, Vec<u8>> {
        VECTORS
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(|l| {
                let (n, h) = l.split_once(' ').unwrap();
                (n, hex(h))
            })
            .collect()
    }

    fn v(name: &str) -> Vec<u8> {
        vectors().get(name).unwrap_or_else(|| panic!("no vector {name}")).clone()
    }

    /// Everything that happened, in order: SCMI requests by the vector name
    /// they equal, RCC reads and writes, GPU register reads.
    #[derive(Debug, PartialEq, Clone)]
    enum Ev {
        Scmi(&'static str),
        RccR(u32),
        RccW(u32),
        Gpu(usize),
    }

    type Events = Rc<RefCell<Vec<Ev>>>;

    /// Answers each request with the next scripted reply after checking the
    /// request equals the named vector byte for byte.
    struct Script {
        steps: Vec<(&'static str, Result<Vec<u8>, i32>)>,
        ev: Events,
    }

    impl Transport for Script {
        fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Result<usize, i32> {
            assert!(!self.steps.is_empty(), "unscripted request {tx:02x?}");
            let (name, reply) = self.steps.remove(0);
            assert_eq!(tx, v(name).as_slice(), "request is not vector {name}");
            self.ev.borrow_mut().push(Ev::Scmi(name));
            let r = reply?;
            rx[..r.len()].copy_from_slice(&r);
            Ok(r.len())
        }
    }

    struct Regs {
        reg: RefCell<u32>,
        ev: Events,
    }

    const RCC_BASE: usize = 0x4420_0000;

    impl Mmio for Regs {
        fn read32(&self, addr: usize) -> u32 {
            assert_eq!(addr, RCC_BASE + rcc::GPUCFGR);
            let r = *self.reg.borrow();
            self.ev.borrow_mut().push(Ev::RccR(r));
            r
        }
        fn write32(&self, addr: usize, val: u32) {
            assert_eq!(addr, RCC_BASE + rcc::GPUCFGR);
            self.ev.borrow_mut().push(Ev::RccW(val));
            *self.reg.borrow_mut() = val;
        }
        fn read8(&self, _: usize) -> u8 {
            unreachable!()
        }
        fn write8(&self, _: usize, _: u8) {
            unreachable!()
        }
    }

    #[derive(Default)]
    struct Lines(Vec<String>);
    impl Log for Lines {
        fn line(&mut self, s: &str) {
            self.0.push(s.to_string());
        }
    }

    /// The exchange: request vector name, reply vector name.
    fn ok(req: &'static str, rep: &str) -> (&'static str, Result<Vec<u8>, i32>) {
        (req, Ok(v(rep)))
    }

    fn pair(n: &'static str) -> (&'static str, Result<Vec<u8>, i32>) {
        let rep: &'static str = Box::leak(n.replacen("req_", "rep_", 1).into_boxed_str());
        ok(n, rep)
    }

    const UP: [&str; 7] = [
        "req_perf_protocol_version",
        "req_perf_level_get",
        "req_perf_level_set",
        "req_perf_level_get",
        "req_pd_protocol_version",
        "req_pd_state_set_on",
        "req_pd_state_get_on",
    ];

    struct Rig {
        ev: Events,
        t: Script,
        regs: Regs,
        log: Lines,
    }

    fn rig(steps: Vec<(&'static str, Result<Vec<u8>, i32>)>, rcc_init: u32) -> Rig {
        let ev: Events = Rc::default();
        Rig {
            t: Script { steps, ev: ev.clone() },
            regs: Regs { reg: RefCell::new(rcc_init), ev: ev.clone() },
            log: Lines::default(),
            ev,
        }
    }

    fn up_script() -> Vec<(&'static str, Result<Vec<u8>, i32>)> {
        UP.iter().map(|n| pair(n)).collect()
    }

    impl Rig {
        fn up(&mut self, cfg: &Config, idle: &[u32]) -> Result<Up, Error> {
            let r = GpuRcc::new(&self.regs, RCC_BASE);
            let ev = self.ev.clone();
            let mut idle = idle.iter().copied();
            power_up(
                &mut self.t,
                &r,
                |off| {
                    assert!(off < REG_WINDOW);
                    ev.borrow_mut().push(Ev::Gpu(off));
                    idle.next().unwrap()
                },
                &mut self.log,
                cfg,
            )
        }
        fn down(&mut self, cfg: &Config) -> Result<(), Error> {
            let r = GpuRcc::new(&self.regs, RCC_BASE);
            power_down(&mut self.t, &r, &mut self.log, cfg)
        }
        fn events(&self) -> Vec<Ev> {
            self.ev.borrow().clone()
        }
        fn rcc_touched(&self) -> bool {
            self.ev.borrow().iter().any(|e| matches!(e, Ev::RccR(_) | Ev::RccW(_) | Ev::Gpu(_)))
        }
    }

    fn scmi_evs(names: &[&'static str]) -> Vec<Ev> {
        names.iter().map(|n| Ev::Scmi(n)).collect()
    }

    #[test]
    fn constants() {
        assert_eq!((PERF_DOMAIN, POWER_DOMAIN, TOKEN, SCMI_CHANNEL), (1, 0, 1, 0));
        assert_eq!(IDLE_STATE as u32, crate::gpu::vivante::regs::VIVS_HI_IDLE_STATE);
        assert_eq!(IDLE_MASK, !crate::gpu::vivante::regs::VIVS_HI_IDLE_STATE_AXI_LP);
        assert_eq!(Config::DK.level, Level::Current);
    }

    #[test]
    fn power_up_order_and_bytes() {
        let mut r = rig(up_script(), 0x0000_0100);
        let up = r.up(&Config::DK, &[0x0000_0000, 0x7fff_fffe, 0xffff_ffff]).unwrap();
        assert_eq!(up, Up { level_before: 800_000, level: 800_000, rcc: 0x102, idle: 0xffff_ffff, idle_reads: 3 });
        let mut want = scmi_evs(&UP);
        want.extend([
            // read at entry; gate on, reset asserted (read-modify-writes)
            Ev::RccR(0x100),
            Ev::RccR(0x100),
            Ev::RccW(0x102),
            Ev::RccR(0x102),
            Ev::RccW(0x103),
            // read with the reset held, then released
            Ev::RccR(0x103),
            Ev::RccR(0x103),
            Ev::RccW(0x102),
            // read back until released (once here)
            Ev::RccR(0x102),
            Ev::Gpu(IDLE_STATE),
            Ev::Gpu(IDLE_STATE),
            Ev::Gpu(IDLE_STATE),
        ]);
        assert_eq!(r.events(), want);
        assert!(r.t.steps.is_empty());
    }

    #[test]
    fn power_up_log_lines() {
        let mut r = rig(up_script(), 0);
        r.up(&Config::DK, &[0x7fff_ffff]).unwrap();
        assert_eq!(
            r.log.0,
            [
                "scmi > 004c0400",
                "scmi < 004c04000000000000000200",
                "scmi > 084c040001000000",
                "scmi < 084c04000000000000350c00",
                "scmi > 074c04000100000000350c00",
                "scmi < 074c040000000000",
                "scmi > 084c040001000000",
                "scmi < 084c04000000000000350c00",
                "scmi > 00440400",
                "scmi < 004404000000000000000200",
                "scmi > 04440400000000000000000000000000",
                "scmi < 0444040000000000",
                "scmi > 0544040000000000",
                "scmi < 054404000000000000000000",
                "rcc gpucfgr 0x00000000 at entry",
                "rcc gpucfgr 0x00000003 (reset held)",
                "rcc gpucfgr 0x00000002",
                "rcc reset released after 1 reads",
                "gpu idle 0x7fffffff after 1 reads",
            ]
        );
    }

    #[test]
    fn fixed_level_is_set_after_the_current_is_read() {
        // The current level reads 400000; the request is the vector's 800000.
        let mut cur = v("rep_perf_level_get");
        cur[8..12].copy_from_slice(&400_000u32.to_le_bytes());
        let mut s = up_script();
        s[1] = ("req_perf_level_get", Ok(cur));
        let mut r = rig(s, 0);
        let up = r.up(&Config { level: Level::Fixed(800_000), ..Config::DK }, &[0x7fff_ffff]).unwrap();
        assert_eq!((up.level_before, up.level), (400_000, 800_000));
    }

    #[test]
    fn level_readback_mismatch_stops_before_rcc() {
        let mut other = v("rep_perf_level_get");
        other[8..12].copy_from_slice(&1u32.to_le_bytes());
        let mut s = up_script();
        s[3] = ("req_perf_level_get", Ok(other));
        s.truncate(4);
        let mut r = rig(s, 0);
        assert_eq!(r.up(&Config::DK, &[]), Err(Error::Readback { step: Step::PerfLevelCheck, want: 800_000, got: 1 }));
        assert!(!r.rcc_touched());
    }

    #[test]
    fn power_down_order_bytes_and_lines() {
        let s = vec![
            pair("req_pd_protocol_version"),
            ok("req_pd_state_get_on", "rep_pd_state_get_on"),
            pair("req_pd_state_set_off"),
            pair("req_pd_state_get_off"),
        ];
        let mut r = rig(s, 0x102);
        r.down(&Config::DK).unwrap();
        let mut want = vec![Ev::RccR(0x102), Ev::RccW(0x103), Ev::RccR(0x103), Ev::RccW(0x101), Ev::RccR(0x101)];
        want.extend(scmi_evs(&[
            "req_pd_protocol_version",
            "req_pd_state_get_on",
            "req_pd_state_set_off",
            "req_pd_state_get_off",
        ]));
        assert_eq!(r.events(), want);
        assert!(r.t.steps.is_empty());
        assert_eq!(
            r.log.0,
            [
                "rcc gpucfgr 0x00000101",
                "scmi > 00440400",
                "scmi < 004404000000000000000200",
                "scmi > 0544040000000000",
                "scmi < 054404000000000000000000",
                "scmi > 04440400000000000000000000000040",
                "scmi < 0444040000000000",
                "scmi > 0544040000000000",
                "scmi < 054404000000000000000040",
            ]
        );
    }

    #[test]
    fn power_down_of_a_domain_already_off_sends_no_set() {
        // After an ON that failed in ST's driver an OFF is never answered
        // (mod_stm32_pd.c:63-65), and the server hangs: read first, and send
        // no POWER_STATE_SET when the domain reads off.
        let s = vec![pair("req_pd_protocol_version"), ok("req_pd_state_get_on", "rep_pd_state_get_off")];
        let mut r = rig(s, 0x102);
        r.down(&Config::DK).unwrap();
        assert!(r.t.steps.is_empty());
        assert_eq!(r.log.0.last().unwrap(), "power domain 0 already off");
        assert!(!r.events().contains(&Ev::Scmi("req_pd_state_set_off")));
    }

    #[test]
    fn power_down_refused_set_and_readback() {
        let s = vec![
            pair("req_pd_protocol_version"),
            ok("req_pd_state_get_on", "rep_pd_state_get_on"),
            ("req_pd_state_set_off", Ok(status_reply("req_pd_state_set_off", scmi::STATUS_GENERIC_ERROR))),
        ];
        let mut r = rig(s, 0x102);
        assert_eq!(r.down(&Config::DK), Err(Error::Refused { step: Step::PowerOff, status: Status::GenericError }));
        let s = vec![
            pair("req_pd_protocol_version"),
            ok("req_pd_state_get_on", "rep_pd_state_get_on"),
            pair("req_pd_state_set_off"),
            ok("req_pd_state_get_off", "rep_pd_state_get_on"),
        ];
        let mut r = rig(s, 0x102);
        assert_eq!(r.down(&Config::DK), Err(Error::Readback { step: Step::PowerOffCheck, want: 0x4000_0000, got: 0 }));
    }

    #[test]
    fn requests_stay_off_optee_traps() {
        // Every request power_up and power_down send, checked against the
        // inputs that hang or panic ST's SCMI server: power-domain message
        // ids 6 and 7 have no handler (mod_scmi_power_domain.c:158-176,
        // :1023); domain 1 ("system") never answers an OFF (mod_stm32_pd.c:
        // 36-42); a state other than ON or OFF that passes the mask is never
        // answered (mod_power_domain.c:1542-1543, mod_scmi_power_domain.c:
        // 1231); performance domain 0 is the CPU's (scmi_server_scpfw.c:
        // 358-383).
        let names = [
            "req_perf_protocol_version",
            "req_perf_level_get",
            "req_perf_level_set",
            "req_pd_protocol_version",
            "req_pd_state_set_on",
            "req_pd_state_get_on",
            "req_pd_state_set_off",
            "req_pd_state_get_off",
        ];
        for n in names {
            let b = v(n);
            let w = |i: usize| scmi::word(&b, i);
            let hdr = w(0);
            let (msg, kind, proto, token) = (hdr & 0xff, (hdr >> 8) & 3, (hdr >> 10) & 0xff, hdr >> 18);
            assert_eq!((kind, token), (0, TOKEN as u32), "{n}");
            match proto as u8 {
                scmi::PROTO_POWER => {
                    assert!([0, 4, 5].contains(&msg), "{n}");
                    if msg == 4 {
                        assert_eq!(b.len(), 16, "{n}");
                        assert_eq!((w(1), w(2)), (0, POWER_DOMAIN), "{n}: flags, domain");
                        assert!([scmi::POWER_ON, scmi::POWER_OFF].contains(&w(3)), "{n}");
                    }
                    if msg == 5 {
                        assert_eq!((b.len(), w(1)), (8, POWER_DOMAIN), "{n}");
                    }
                }
                scmi::PROTO_PERF => {
                    assert!([0, 7, 8].contains(&msg), "{n}");
                    if msg != 0 {
                        assert_eq!(w(1), PERF_DOMAIN, "{n}");
                    }
                }
                p => panic!("{n}: protocol {p:#x}"),
            }
        }
        assert_eq!((scmi::POWER_ON, scmi::POWER_OFF), (0, 0x4000_0000));
    }

    /// Refuse step `at` of the power-up with `reply`; nothing after it is
    /// sent and the RCC is not touched.
    fn refused_at(at: usize, reply: Result<Vec<u8>, i32>) -> (Result<Up, Error>, Rig) {
        let mut s = up_script();
        s[at].1 = reply;
        s.truncate(at + 1);
        let mut r = rig(s, 0);
        let e = r.up(&Config::DK, &[]);
        assert_eq!(r.events(), scmi_evs(&UP[..=at]));
        assert!(!r.rcc_touched());
        assert!(r.t.steps.is_empty());
        (e, r)
    }

    fn status_reply(req: &str, code: i32) -> Vec<u8> {
        let mut b = v(req)[..4].to_vec();
        b.extend(code.to_le_bytes());
        b
    }

    #[test]
    fn not_supported_stops_before_rcc() {
        for at in 0..UP.len() {
            let (e, _) = refused_at(at, Ok(status_reply(UP[at], scmi::STATUS_NOT_SUPPORTED)));
            assert!(matches!(e, Err(Error::Refused { status: Status::NotSupported, .. })), "{at}: {e:?}");
        }
    }

    #[test]
    fn invalid_parameters_stops_before_rcc() {
        // The vector's own refusal reply, on POWER_STATE_SET.
        let (e, r) = refused_at(5, Ok(v("rep_pd_state_set_async_flag_rejected")));
        assert_eq!(e, Err(Error::Refused { step: Step::PowerOn, status: Status::InvalidParameters }));
        assert_eq!(r.log.0.last().unwrap(), "scmi < 04440400feffffff");
        let (e, _) = refused_at(2, Ok(v("rep_perf_level_set_out_of_range")));
        assert_eq!(e, Err(Error::Refused { step: Step::PerfLevelSet, status: Status::OutOfRange }));
        let (e, _) = refused_at(1, Ok(v("rep_perf_level_get_unknown_domain")));
        assert_eq!(e, Err(Error::Refused { step: Step::PerfLevelGet, status: Status::NotFound }));
    }

    #[test]
    fn denied_level_while_supply_is_on_stops_before_rcc() {
        let (e, _) = refused_at(2, Ok(status_reply("req_perf_level_set", scmi::STATUS_DENIED)));
        assert_eq!(e, Err(Error::Refused { step: Step::PerfLevelSet, status: Status::Denied }));
    }

    #[test]
    fn wrong_echo_stops_before_rcc() {
        // A reply that answers another message (POWER_STATE_GET's to the SET).
        let (e, _) = refused_at(5, Ok(v("rep_pd_state_get_on")));
        assert_eq!(e, Err(Error::Echo { step: Step::PowerOn, sent: 0x0004_4404, got: 0x0004_4405 }));
        // The token differs.
        let mut b = v("rep_perf_protocol_version");
        b[2] = 0x08;
        let (e, _) = refused_at(0, Ok(b));
        assert_eq!(e, Err(Error::Echo { step: Step::PerfVersion, sent: 0x0004_4c00, got: 0x0008_4c00 }));
    }

    #[test]
    fn reply_never_written_stops_before_rcc() {
        // A dropped message comes back as the whole cleared reply buffer
        // (mod_msg_smt.c:286-296, scmi.c:170-174): header 0, never a success.
        for at in 0..UP.len() {
            let (e, _) = refused_at(at, Ok(vec![0; MAX_MSG]));
            assert!(matches!(e, Err(Error::Echo { got: 0, .. })), "{at}: {e:?}");
        }
    }

    #[test]
    fn transport_and_length_errors_stop_before_rcc() {
        let (e, r) = refused_at(4, Err(-7));
        assert_eq!(e, Err(Error::Transport { step: Step::PowerVersion, code: -7 }));
        assert_eq!(r.log.0.last().unwrap(), "scmi ! transport -7");
        let (e, _) = refused_at(6, Ok(v("rep_pd_state_get_on")[..4].to_vec()));
        assert_eq!(e, Err(Error::Length { step: Step::PowerOnCheck, len: 4 }));
        // Status success without the value asked for.
        let (e, _) = refused_at(1, Ok(status_reply("req_perf_level_get", 0)));
        assert_eq!(e, Err(Error::Length { step: Step::PerfLevelGet, len: 8 }));
    }

    #[test]
    fn wrong_version_stops_before_rcc() {
        let mut b = v("rep_pd_protocol_version");
        b[8..12].copy_from_slice(&0x0003_0000u32.to_le_bytes());
        let (e, _) = refused_at(4, Ok(b));
        assert_eq!(e, Err(Error::Version { step: Step::PowerVersion, version: 0x0003_0000 }));
    }

    #[test]
    fn domain_not_on_stops_before_rcc() {
        let (e, _) = refused_at(6, Ok(v("rep_pd_state_get_off")));
        assert_eq!(e, Err(Error::Readback { step: Step::PowerOnCheck, want: 0, got: 0x4000_0000 }));
    }

    #[test]
    fn idle_timeout() {
        let mut r = rig(up_script(), 0);
        let e = r.up(&Config { idle_reads: 3, ..Config::DK }, &[0, 1, 0x8000_0000]);
        assert_eq!(e, Err(Error::IdleTimeout { reads: 3, last: 0x8000_0000 }));
        assert_eq!(r.events().iter().filter(|e| **e == Ev::Gpu(IDLE_STATE)).count(), 3);
        assert_eq!(r.log.0.last().unwrap(), "gpu not idle 0x80000000 after 3 reads");
    }

    #[test]
    fn rcc_readback_that_holds_reset_is_an_error() {
        /// A register whose reset bit sticks.
        struct Sticky(RefCell<u32>);
        impl Mmio for Sticky {
            fn read32(&self, _: usize) -> u32 {
                *self.0.borrow()
            }
            fn write32(&self, _: usize, v: u32) {
                *self.0.borrow_mut() = v | rcc::RESET;
            }
            fn read8(&self, _: usize) -> u8 {
                unreachable!()
            }
            fn write8(&self, _: usize, _: u8) {
                unreachable!()
            }
        }
        let ev: Events = Rc::default();
        let mut t = Script { steps: up_script(), ev };
        let m = Sticky(RefCell::new(0));
        let mut log = Lines::default();
        let e = power_up(&mut t, &GpuRcc::new(&m, 0), |_| panic!("no GPU read"), &mut log, &Config::DK);
        assert_eq!(e, Err(Error::Rcc { raw: 3 }));
        assert_eq!(log.0[log.0.len() - 1], format!("rcc reset still held after {} reads", rcc::RELEASE_READS));
    }

    #[test]
    fn a_reset_release_that_lags_is_waited_for() {
        // The DK (2026-11-21): one read right after the release showed
        // 0x00000007 (bit 2 set at entry, the reset bit still set); the
        // reset bit here clears on the fourth read.
        struct Lagging {
            reg: RefCell<u32>,
            lag: RefCell<u32>,
        }
        impl Mmio for Lagging {
            fn read32(&self, _: usize) -> u32 {
                let mut lag = self.lag.borrow_mut();
                let r = *self.reg.borrow();
                if r & rcc::RESET == 0 && *lag > 0 {
                    *lag -= 1;
                    return r | rcc::RESET;
                }
                r
            }
            fn write32(&self, _: usize, v: u32) {
                *self.reg.borrow_mut() = v;
            }
            fn read8(&self, _: usize) -> u8 {
                unreachable!()
            }
            fn write8(&self, _: usize, _: u8) {
                unreachable!()
            }
        }
        let ev: Events = Rc::default();
        let mut t = Script { steps: up_script(), ev };
        // lag 0 until the reset is first set, so the entry and gate reads are plain
        let m = Lagging { reg: RefCell::new(0x4), lag: RefCell::new(0) };
        let r = GpuRcc::new(&m, 0);
        let mut log = Lines::default();
        let mut armed = false;
        let up = power_up(
            &mut t,
            &r,
            |_| 0x7fff_ffff,
            &mut Hook(&mut log, |line: &str| {
                if line.ends_with("(reset held)") && !armed {
                    armed = true;
                    *m.lag.borrow_mut() = 3;
                }
            }),
            &Config::DK,
        )
        .unwrap();
        assert_eq!((up.rcc, up.idle), (0x6, 0x7fff_ffff));
        let rcc_lines: Vec<&str> = log.0.iter().map(String::as_str).filter(|l| l.starts_with("rcc ")).collect();
        assert_eq!(
            rcc_lines,
            [
                "rcc gpucfgr 0x00000004 at entry",
                "rcc gpucfgr 0x00000007 (reset held)",
                "rcc gpucfgr 0x00000006",
                "rcc reset released after 4 reads",
            ]
        );
    }

    /// A log sink that also calls `f` with each line (to change the fake
    /// register at a point of the sequence).
    struct Hook<'a, F: FnMut(&str)>(&'a mut Lines, F);
    impl<F: FnMut(&str)> Log for Hook<'_, F> {
        fn line(&mut self, s: &str) {
            (self.1)(s);
            self.0.line(s);
        }
    }

    #[test]
    fn status_codes() {
        assert_eq!(Status::from_code(-1), Status::NotSupported);
        assert_eq!(Status::from_code(-2), Status::InvalidParameters);
        assert_eq!(Status::from_code(-10), Status::ProtocolError);
        assert_eq!(Status::from_code(-42), Status::Other(-42));
    }

    /// The firmware [`fw_state`] reads: answers each read message from a
    /// table and records every request (protocol, message, payload).
    struct Fw {
        sent: Vec<(u8, u8, Vec<u32>)>,
        levels: Vec<u32>,
        per_reply: usize,
        fail: Option<(u8, u8)>,
    }

    fn name4(s: &str) -> [u32; 4] {
        let mut b = [0u8; 16];
        b[..s.len()].copy_from_slice(s.as_bytes());
        [0, 4, 8, 12].map(|i| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]))
    }

    impl Fw {
        fn new() -> Fw {
            Fw { sent: vec![], levels: vec![400_000, 600_000, 800_000], per_reply: 9, fail: None }
        }
        fn answer(&self, proto: u8, msg: u8, p: &[u32]) -> Result<Vec<u32>, i32> {
            if self.fail == Some((proto, msg)) {
                return Err(scmi::STATUS_DENIED);
            }
            let n = |s: &str, first: u32| {
                let w = name4(s);
                vec![first, w[0], w[1], w[2], w[3]]
            };
            Ok(match (proto, msg) {
                (scmi::PROTO_POWER, scmi::POWER_STATE_GET) => vec![scmi::POWER_OFF],
                (scmi::PROTO_PERF, scmi::PROTOCOL_VERSION) => vec![0x0002_0000],
                (scmi::PROTO_PERF, scmi::PROTOCOL_ATTRIBUTES) => vec![2, 0, 0, 0],
                (scmi::PROTO_PERF, scmi::PERF_DOMAIN_ATTRIBUTES) => {
                    let w = name4("gpu");
                    vec![0, 1000, 800_000, 800_000, w[0], w[1], w[2], w[3]]
                }
                (scmi::PROTO_PERF, scmi::PERF_DESCRIBE_LEVELS) => {
                    let from = p[1] as usize;
                    let to = (from + self.per_reply).min(self.levels.len());
                    let mut v = vec![(to - from) as u32 | ((self.levels.len() - to) as u32) << 16];
                    for l in &self.levels[from..to] {
                        v.extend([*l, *l / 1000, 100]);
                    }
                    v
                }
                (scmi::PROTO_PERF, scmi::PERF_LIMITS_GET) => vec![800_000, 400_000],
                (scmi::PROTO_PERF, scmi::PERF_LEVEL_GET) => vec![600_000],
                (scmi::PROTO_VOLTAGE, scmi::PROTOCOL_ATTRIBUTES) => vec![2],
                (scmi::PROTO_VOLTAGE, scmi::VOLTAGE_DOMAIN_ATTRIBUTES) => n(["vddcore", "VDDGPU"][p[0] as usize], 0),
                (scmi::PROTO_VOLTAGE, scmi::VOLTAGE_CONFIG_GET) => vec![7],
                (scmi::PROTO_VOLTAGE, scmi::VOLTAGE_LEVEL_GET) => vec![[820_000, 900_000][p[0] as usize]],
                (scmi::PROTO_CLOCK, scmi::PROTOCOL_ATTRIBUTES) => vec![3],
                (scmi::PROTO_CLOCK, scmi::CLOCK_ATTRIBUTES) => {
                    n(["ck_icn_ls", "ck_pll3", "ck_ker_gpu"][p[0] as usize], 1)
                }
                (scmi::PROTO_CLOCK, scmi::CLOCK_RATE_GET) => vec![[0, 1_600_000_000, 800_000_000][p[0] as usize], 0],
                _ => panic!("unexpected message {proto:#x}/{msg:#x}"),
            })
        }
    }

    impl Transport for Fw {
        fn transfer(&mut self, tx: &[u8], rx: &mut [u8]) -> Result<usize, i32> {
            let hdr = scmi::word(tx, 0);
            let (msg, proto) = ((hdr & 0xff) as u8, ((hdr >> 10) & 0xff) as u8);
            let p: Vec<u32> = (1..tx.len() / 4).map(|i| scmi::word(tx, i)).collect();
            self.sent.push((proto, msg, p.clone()));
            let (status, vals) = match self.answer(proto, msg, &p) {
                Ok(v) => (0, v),
                Err(s) => (s, vec![]),
            };
            rx[..4].copy_from_slice(&hdr.to_le_bytes());
            rx[4..8].copy_from_slice(&status.to_le_bytes());
            for (i, v) in vals.iter().enumerate() {
                rx[8 + 4 * i..12 + 4 * i].copy_from_slice(&v.to_le_bytes());
            }
            Ok(8 + 4 * vals.len())
        }
    }

    fn fw_lines(log: &Lines) -> Vec<&str> {
        log.0.iter().map(String::as_str).filter(|l| l.starts_with("fw ")).collect()
    }

    #[test]
    fn fw_state_reads_everything_and_sets_nothing() {
        let mut t = Fw::new();
        let mut log = Lines::default();
        let st = fw_state(&mut t, &mut log, &Config::DK);
        assert_eq!(
            st,
            FwState {
                pd_state: Some(scmi::POWER_OFF),
                level: Some(600_000),
                limits: Some((800_000, 400_000)),
                sustained_khz: Some(800_000),
                levels: 3,
                vgpu_uv: Some(900_000),
                gpu_clock_hz: Some(800_000_000),
                queries: 20,
                failed: 0,
            }
        );
        assert_eq!(
            fw_lines(&log),
            [
                "fw power-domain 0 state 0x40000000 (off)",
                "fw perf version 0x00020000",
                "fw perf attributes 0x00000002 domains 2 stats 0x0000000000000000+0",
                "fw perf domain 1 attributes 0x00000000 rate-limit-us 1000 sustained-khz 800000 sustained-level 800000 name gpu",
                "fw perf domain 1 level[0] 400000 cost 400 latency-us 100",
                "fw perf domain 1 level[1] 600000 cost 600 latency-us 100",
                "fw perf domain 1 level[2] 800000 cost 800 latency-us 100",
                "fw perf domain 1 limits max 800000 min 400000",
                "fw perf domain 1 level 600000",
                "fw voltage domains 2",
                "fw voltage domain 0 vddcore config 0x7 level 820000 uV",
                "fw voltage domain 1 VDDGPU config 0x7 level 900000 uV",
                "fw clocks 3",
                "fw clock 1 ck_pll3 enabled 1 rate 1600000000 Hz",
                "fw clock 2 ck_ker_gpu enabled 1 rate 800000000 Hz",
                "fw queries 20 failed 0",
            ]
        );
        // Read messages only, the GPU's domains only: no *_SET, no
        // POWER_STATE_SET, nothing to performance domain 0 (the CPU's).
        for (proto, msg, p) in &t.sent {
            match *proto {
                scmi::PROTO_POWER => assert_eq!((*msg, p.as_slice()), (scmi::POWER_STATE_GET, &[POWER_DOMAIN][..])),
                scmi::PROTO_PERF => {
                    assert!([0, 1, 3, 4, 6, 8].contains(msg), "perf {msg:#x}");
                    if *msg >= 3 {
                        assert_eq!(p[0], PERF_DOMAIN);
                    }
                }
                scmi::PROTO_VOLTAGE => assert!([1, 3, 6, 8].contains(msg), "voltage {msg:#x}"),
                scmi::PROTO_CLOCK => assert!([1, 3, 6].contains(msg), "clock {msg:#x}"),
                p => panic!("protocol {p:#x}"),
            }
        }
        // the request is on the log before its reply
        assert_eq!(log.0[0], "scmi > 0544040000000000");
    }

    #[test]
    fn fw_state_walks_levels_over_several_replies() {
        let mut t = Fw::new();
        t.levels = (1..=7).map(|i| i * 100_000).collect();
        t.per_reply = 3;
        let mut log = Lines::default();
        let st = fw_state(&mut t, &mut log, &Config::DK);
        assert_eq!(st.levels, 7);
        let idx: Vec<u32> = t
            .sent
            .iter()
            .filter(|(pr, m, _)| (*pr, *m) == (scmi::PROTO_PERF, scmi::PERF_DESCRIBE_LEVELS))
            .map(|s| s.2[1])
            .collect();
        assert_eq!(idx, [0, 3, 6]);
        assert!(fw_lines(&log).contains(&"fw perf domain 1 level[6] 700000 cost 700 latency-us 100"));
    }

    #[test]
    fn fw_state_failure_is_a_line_and_the_rest_is_read() {
        let mut t = Fw::new();
        t.fail = Some((scmi::PROTO_VOLTAGE, scmi::VOLTAGE_LEVEL_GET));
        let mut log = Lines::default();
        let st = fw_state(&mut t, &mut log, &Config::DK);
        assert_eq!((st.vgpu_uv, st.failed, st.gpu_clock_hz), (None, 2, Some(800_000_000)));
        let l = fw_lines(&log);
        assert!(l.contains(&"fw ! voltage level: status -3"));
        assert!(l.contains(&"fw voltage domain 1 VDDGPU config 0x7 level n/a"));
        assert_eq!(*l.last().unwrap(), "fw queries 20 failed 2");
        // a transport failure too
        struct Dead;
        impl Transport for Dead {
            fn transfer(&mut self, _: &[u8], _: &mut [u8]) -> Result<usize, i32> {
                Err(-5)
            }
        }
        let mut log = Lines::default();
        let st = fw_state(&mut Dead, &mut log, &Config::DK);
        assert_eq!(st, FwState { queries: 9, failed: 9, ..FwState::default() });
        assert_eq!(fw_lines(&log)[0], "fw ! power state: transport -5");
    }

    #[test]
    fn describe_levels_lists_the_values_and_sends_reads_only() {
        let mut t = Fw::new();
        t.levels = (1..=7).map(|i| i * 100_000).collect();
        t.per_reply = 3;
        let mut log = Lines::default();
        let mut out = [0u32; 8];
        assert_eq!(describe_levels(&mut t, &mut log, &Config::DK, &mut out), 7);
        assert_eq!(out, [100_000, 200_000, 300_000, 400_000, 500_000, 600_000, 700_000, 0]);
        assert_eq!(log.0.last().unwrap(), "levels 7: 100000 200000 300000 400000 500000 600000 700000");
        let sent: Vec<(u8, u8, Vec<u32>)> = t.sent.clone();
        assert_eq!(sent[0], (scmi::PROTO_PERF, scmi::PROTOCOL_VERSION, vec![]));
        for (proto, msg, p) in &sent[1..] {
            assert_eq!((*proto, *msg, p[0]), (scmi::PROTO_PERF, scmi::PERF_DESCRIBE_LEVELS, PERF_DOMAIN));
        }
        let idx: Vec<u32> = sent[1..].iter().map(|s| s.2[1]).collect();
        assert_eq!(idx, [0, 3, 6]);
    }

    #[test]
    fn describe_levels_stops_at_the_buffer_and_on_a_failure() {
        let mut t = Fw::new();
        let mut log = Lines::default();
        let mut out = [0u32; 2];
        assert_eq!(describe_levels(&mut t, &mut log, &Config::DK, &mut out), 2);
        assert_eq!(out, [400_000, 600_000]);
        assert_eq!(log.0.last().unwrap(), "levels 2: 400000 600000");

        let mut t = Fw::new();
        t.fail = Some((scmi::PROTO_PERF, scmi::PERF_DESCRIBE_LEVELS));
        let mut log = Lines::default();
        let mut out = [0u32; 4];
        assert_eq!(describe_levels(&mut t, &mut log, &Config::DK, &mut out), 0);
        assert!(log.0.iter().any(|l| l.starts_with("fw ! perf levels: status ")));
        assert_eq!(log.0.last().unwrap(), "levels 0:");
    }
}
