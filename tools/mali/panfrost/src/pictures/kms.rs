// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A picture on the screen through DRM/KMS (Linux): two dumb buffers, the
//! legacy mode set, the CRTC given back as it was found. The first DRM card
//! with a connected connector is used (a panfrost node has none), its mode
//! 1920x1080 at the rate nearest 60 Hz when the connector offers one, else
//! its preferred mode. tools/kexec-zephyr/t6-kms-mode.py's hold is the same
//! order in Python for another board.
//!
//! The structures and numbers are include/uapi/drm/drm_mode.h's; the tests
//! pin the sizes, which are part of each ioctl's number.

use super::draw::SIZE;
use super::image::text_distance;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct ModeInfo {
    clock: u32,
    /// hdisplay, hsync_start, hsync_end, htotal, hskew, then the same five
    /// (vscan last) for the lines.
    h: [u16; 5],
    v: [u16; 5],
    vrefresh: u32,
    flags: u32,
    kind: u32,
    name: [u8; 32],
}
const PREFERRED: u32 = 1 << 3;
const INTERLACE: u32 = 1 << 4;

impl ModeInfo {
    const NONE: ModeInfo = ModeInfo { clock: 0, h: [0; 5], v: [0; 5], vrefresh: 0, flags: 0, kind: 0, name: [0; 32] };
}

#[repr(C)]
#[derive(Default)]
struct CardRes {
    fbs: u64,
    crtcs: u64,
    connectors: u64,
    encoders: u64,
    /// fbs, crtcs, connectors, encoders
    count: [u32; 4],
    size: [u32; 4],
}

#[repr(C)]
#[derive(Default)]
struct GetConnector {
    encoders: u64,
    modes: u64,
    props: u64,
    prop_values: u64,
    count_modes: u32,
    count_props: u32,
    count_encoders: u32,
    encoder: u32,
    id: u32,
    kind: u32,
    kind_id: u32,
    connection: u32,
    mm: [u32; 2],
    subpixel: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Default)]
struct GetEncoder {
    id: u32,
    kind: u32,
    crtc: u32,
    possible_crtcs: u32,
    possible_clones: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Crtc {
    connectors: u64,
    count: u32,
    id: u32,
    fb: u32,
    x: u32,
    y: u32,
    gamma: u32,
    valid: u32,
    mode: ModeInfo,
}

#[repr(C)]
#[derive(Default)]
struct CreateDumb {
    h: u32,
    w: u32,
    bpp: u32,
    flags: u32,
    handle: u32,
    pitch: u32,
    size: u64,
}

#[repr(C)]
#[derive(Default)]
struct MapDumb {
    handle: u32,
    pad: u32,
    offset: u64,
}

#[repr(C)]
#[derive(Default)]
struct FbCmd {
    id: u32,
    w: u32,
    h: u32,
    pitch: u32,
    bpp: u32,
    depth: u32,
    handle: u32,
}

/// `_IOWR('d', nr, T)`.
const fn iowr<T>(nr: u32) -> u32 {
    0xc000_0000 | ((size_of::<T>() as u32) << 16) | (0x64 << 8) | nr
}
const SET_MASTER: u32 = 0x641e;

fn io<T>(f: &File, nr: u32, arg: &mut T, what: &str) -> Result<(), String> {
    loop {
        // SAFETY: a live #[repr(C)] structure of the size the number holds;
        // the arrays it points at live across the call.
        if unsafe { libc::ioctl(f.as_raw_fd(), iowr::<T>(nr) as _, std::ptr::from_mut(arg)) } >= 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if !matches!(e.raw_os_error(), Some(libc::EINTR | libc::EAGAIN)) {
            return Err(format!("{what}: {e}"));
        }
    }
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

/// SIGTERM, SIGINT and SIGHUP end the show, which then gives the screen
/// back.
pub fn catch_signals() {
    for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only stores to an atomic.
        unsafe { libc::signal(s, stop as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
}

pub fn stopped() -> bool {
    STOP.load(Ordering::Relaxed)
}

/// The connector to use: its card, itself, its encoders and its modes.
struct Output {
    card: File,
    path: String,
    crtcs: Vec<u32>,
    connector: GetConnector,
    encoders: Vec<u32>,
    modes: Vec<ModeInfo>,
}

fn outputs(path: &str) -> Result<Vec<Output>, String> {
    let open = || OpenOptions::new().read(true).write(true).open(path).map_err(|e| format!("{path}: {e}"));
    let card = open()?;
    let mut r = CardRes::default();
    io(&card, 0xa0, &mut r, path)?;
    let (mut crtcs, mut connectors) = (vec![0u32; r.count[1] as usize], vec![0u32; r.count[2] as usize]);
    r = CardRes { count: [0, r.count[1], r.count[2], 0], ..CardRes::default() };
    r.crtcs = crtcs.as_mut_ptr() as u64;
    r.connectors = connectors.as_mut_ptr() as u64;
    io(&card, 0xa0, &mut r, path)?;
    let mut o = vec![];
    for id in connectors {
        let mut c = GetConnector { id, ..GetConnector::default() };
        io(&card, 0xa7, &mut c, "GETCONNECTOR")?;
        let mut modes = vec![ModeInfo::NONE; c.count_modes as usize];
        let mut encoders = vec![0u32; c.count_encoders as usize];
        let mut c = GetConnector {
            id,
            modes: modes.as_mut_ptr() as u64,
            count_modes: c.count_modes,
            encoders: encoders.as_mut_ptr() as u64,
            count_encoders: c.count_encoders,
            ..GetConnector::default()
        };
        io(&card, 0xa7, &mut c, "GETCONNECTOR")?;
        modes.truncate(c.count_modes as usize);
        encoders.truncate(c.count_encoders as usize);
        o.push(Output { card: open()?, path: path.into(), crtcs: crtcs.clone(), connector: c, encoders, modes });
    }
    Ok(o)
}

fn all_outputs() -> Result<Vec<Output>, String> {
    let (mut o, mut why) = (vec![], vec![]);
    for k in 0..8 {
        let p = format!("/dev/dri/card{k}");
        if std::path::Path::new(&p).exists() {
            match outputs(&p) {
                Ok(v) => o.extend(v),
                Err(e) => why.push(e),
            }
        }
    }
    if o.is_empty() {
        return Err(format!("no DRM card with a connector ({})", why.join("; ")));
    }
    Ok(o)
}

fn choose(modes: &[ModeInfo]) -> Option<ModeInfo> {
    let full = modes.iter().filter(|m| m.h[0] == 1920 && m.v[0] == 1080 && m.flags & INTERLACE == 0);
    full.min_by_key(|m| (m.vrefresh.abs_diff(60), m.kind & PREFERRED == 0))
        .or_else(|| modes.iter().find(|m| m.kind & PREFERRED != 0))
        .or_else(|| modes.first())
        .copied()
}

fn mode_name(m: &ModeInfo) -> String {
    format!("{}x{} at {} Hz ({} kHz)", m.h[0], m.v[0], m.vrefresh, m.clock)
}

/// What `modes` prints. Nothing is set.
pub fn describe() -> Result<(), String> {
    for o in all_outputs()? {
        let c = &o.connector;
        let connected = c.connection == 1;
        println!("{} connector {} (type {}): {}", o.path, c.id, c.kind, if connected { "connected" } else { "no" });
        if let Some(m) = choose(&o.modes) {
            println!("  first of {} modes: {}; to set: {}", o.modes.len(), mode_name(&o.modes[0]), mode_name(&m));
        }
    }
    Ok(())
}

struct Buffer {
    fb: u32,
    map: *mut u32,
    size: usize,
    stride: usize,
}

pub struct Screen {
    card: File,
    connector: u32,
    before: Crtc,
    mode: ModeInfo,
    buffers: Vec<Buffer>,
    next: usize,
    closed: bool,
    pub what: String,
}

impl Screen {
    pub fn open() -> Result<Screen, String> {
        let o = all_outputs()?
            .into_iter()
            .find(|o| o.connector.connection == 1 && !o.modes.is_empty())
            .ok_or("no connected screen")?;
        // SAFETY: no argument.
        if unsafe { libc::ioctl(o.card.as_raw_fd(), SET_MASTER as _, 0) } < 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!("{}: another program holds the screen (a display server?), or not root: {e}", o.path));
        }
        let mode = choose(&o.modes).ok_or("no mode")?;
        /* the CRTC that drives the connector now, else the first its
         * encoders allow */
        let mut crtc = 0;
        if o.connector.encoder != 0 {
            let mut e = GetEncoder { id: o.connector.encoder, ..GetEncoder::default() };
            io(&o.card, 0xa6, &mut e, "GETENCODER")?;
            crtc = e.crtc;
        }
        for id in &o.encoders {
            if crtc == 0 {
                let mut e = GetEncoder { id: *id, ..GetEncoder::default() };
                io(&o.card, 0xa6, &mut e, "GETENCODER")?;
                crtc = (0..o.crtcs.len()).find(|i| e.possible_crtcs & (1 << i) != 0).map_or(0, |i| o.crtcs[i]);
            }
        }
        if crtc == 0 {
            return Err("no CRTC for the connector".into());
        }
        let mut before = Crtc { id: crtc, ..NO_CRTC };
        io(&o.card, 0xa1, &mut before, "GETCRTC")?;
        let what = format!("{} connector {}, {}", o.path, o.connector.id, mode_name(&mode));
        let mut s = Screen {
            card: o.card,
            connector: o.connector.id,
            before,
            mode,
            buffers: vec![],
            next: 0,
            closed: false,
            what,
        };
        for _ in 0..2 {
            let b = s.buffer()?;
            s.buffers.push(b);
        }
        Ok(s)
    }

    fn buffer(&self) -> Result<Buffer, String> {
        let (w, h) = (u32::from(self.mode.h[0]), u32::from(self.mode.v[0]));
        let mut d = CreateDumb { w, h, bpp: 32, ..CreateDumb::default() };
        io(&self.card, 0xb2, &mut d, "CREATE_DUMB")?;
        let mut f = FbCmd { w, h, pitch: d.pitch, bpp: 32, depth: 24, handle: d.handle, ..FbCmd::default() };
        io(&self.card, 0xae, &mut f, "ADDFB")?;
        let mut m = MapDumb { handle: d.handle, ..MapDumb::default() };
        io(&self.card, 0xb3, &mut m, "MAP_DUMB")?;
        let size = d.size as usize;
        // SAFETY: a new mapping of the buffer just made.
        let map = unsafe {
            let rw = libc::PROT_READ | libc::PROT_WRITE;
            libc::mmap(std::ptr::null_mut(), size, rw, libc::MAP_SHARED, self.card.as_raw_fd(), m.offset as _)
        };
        if map == libc::MAP_FAILED {
            return Err(format!("mmap of the screen's buffer: {}", std::io::Error::last_os_error()));
        }
        Ok(Buffer { fb: f.id, map: map.cast(), size, stride: d.pitch as usize / 4 })
    }

    fn set(&self, mut c: Crtc) -> Result<(), String> {
        let ids = [self.connector];
        if c.valid != 0 {
            c.connectors = ids.as_ptr() as u64;
            c.count = 1;
        }
        io(&self.card, 0xa2, &mut c, "SETCRTC")
    }

    /// Draw the next picture in the buffer that is not shown, then show it.
    pub fn show(&mut self, draw: impl FnOnce(&mut Canvas)) -> Result<(), String> {
        let b = &self.buffers[self.next];
        let (w, h) = (usize::from(self.mode.h[0]), usize::from(self.mode.v[0]));
        /* composed in ordinary memory: the buffer's is uncached */
        let mut px = vec![0u32; w * h];
        draw(&mut Canvas { w, h, stride: w, px: &mut px });
        for (y, row) in px.chunks(w).enumerate() {
            // SAFETY: rows of `w` within the mapping of `stride` x `h`.
            unsafe { std::ptr::copy_nonoverlapping(row.as_ptr(), b.map.add(y * b.stride), w) };
        }
        let c = Crtc { id: self.before.id, fb: b.fb, valid: 1, mode: self.mode, ..NO_CRTC };
        self.next = 1 - self.next;
        self.set(c)
    }

    /// Give the CRTC back as it was found.
    pub fn close(&mut self) {
        if !std::mem::replace(&mut self.closed, true) {
            let mut c = Crtc { connectors: 0, count: 0, gamma: 0, ..self.before };
            if c.fb == 0 {
                c.valid = 0; /* it showed nothing: off again */
            }
            if let Err(e) = self.set(c) {
                /* the console's own buffer comes back when the card closes */
                eprintln!("the console's mode: {e}");
            }
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.close();
        for b in &self.buffers {
            // SAFETY: this object's own mapping, not used again.
            unsafe { libc::munmap(b.map.cast(), b.size) };
        }
    }
}

const NO_CRTC: Crtc =
    Crtc { connectors: 0, count: 0, id: 0, fb: 0, x: 0, y: 0, gamma: 0, valid: 0, mode: ModeInfo::NONE };

/// XRGB8888 pixels, the first row on top.
pub struct Canvas<'a> {
    pub w: usize,
    pub h: usize,
    pub stride: usize,
    pub px: &'a mut [u32],
}

fn pack(c: [u8; 3]) -> u32 {
    u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])
}

impl Canvas<'_> {
    pub fn fill(&mut self, c: [u8; 3]) {
        self.px.fill(pack(c));
    }

    /// An RGB picture of [`SIZE`] a side, scaled to `side` at (`x0`, `y0`).
    pub fn picture(&mut self, px: &[u8], x0: usize, y0: usize, side: usize) {
        /* for each place along a side: the two texels and the second's
         * share of 256 */
        let at: Vec<(usize, usize, u32)> = (0..side)
            .map(|i| {
                let p = ((i as f64 + 0.5) * SIZE as f64 / side as f64 - 0.5).clamp(0.0, SIZE as f64 - 1.0);
                let a = p.floor() as usize;
                (a, (a + 1).min(SIZE - 1), ((p - p.floor()) * 256.0) as u32)
            })
            .collect();
        for (y, (r0, r1, fy)) in at.iter().enumerate() {
            for (x, (c0, c1, fx)) in at.iter().enumerate() {
                let get = |r: usize, c: usize, k: usize| u32::from(px[(r * SIZE + c) * 3 + k]);
                let o = [0, 1, 2].map(|k| {
                    let a = get(*r0, *c0, k) * (256 - fx) + get(*r0, *c1, k) * fx;
                    let b = get(*r1, *c0, k) * (256 - fx) + get(*r1, *c1, k) * fx;
                    ((a * (256 - fy) + b * fy + 32768) >> 16) as u8
                });
                self.px[(y0 + y) * self.stride + x0 + x] = pack(o);
            }
        }
    }

    /// `text` centred on (`cx`, `cy`), a stroke unit `unit` pixels.
    pub fn text(&mut self, text: &str, cx: usize, cy: usize, unit: f64, c: [u8; 3]) {
        let w = (text.chars().count() as f64 * 6.0 - 2.0) * unit;
        let (x0, y0) = (cx as f64 - w / 2.0, cy as f64 + 3.0 * unit);
        let r = |v: f64, top: usize| v.clamp(0.0, top as f64) as usize;
        for y in r(y0 - 7.0 * unit, self.h)..r(y0 + unit, self.h) {
            for x in r(x0 - unit, self.w)..r(x0 + w + unit, self.w) {
                if text_distance(text, (x as f64 - x0) / unit, (y0 - y as f64) / unit) < 0.45 {
                    self.px[y * self.stride + x] = pack(c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// drm_mode.h's sizes and, through them, the ioctl numbers.
    #[test]
    fn the_structures_have_the_kernels_sizes() {
        assert_eq!(iowr::<CardRes>(0xa0), 0xc040_64a0);
        assert_eq!(iowr::<Crtc>(0xa1), 0xc068_64a1);
        assert_eq!(iowr::<Crtc>(0xa2), 0xc068_64a2);
        assert_eq!(iowr::<GetEncoder>(0xa6), 0xc014_64a6);
        assert_eq!(iowr::<GetConnector>(0xa7), 0xc050_64a7);
        assert_eq!(iowr::<FbCmd>(0xae), 0xc01c_64ae);
        assert_eq!(iowr::<CreateDumb>(0xb2), 0xc020_64b2);
        assert_eq!(iowr::<MapDumb>(0xb3), 0xc010_64b3);
        assert_eq!(size_of::<ModeInfo>(), 68);
    }

    #[test]
    fn full_hd_is_taken_before_the_preferred_mode() {
        let m = |w, h, r, kind, flags| {
            let mut m = ModeInfo { vrefresh: r, kind, flags, ..ModeInfo::NONE };
            (m.h[0], m.v[0]) = (w, h);
            m
        };
        let uhd = m(3840, 2160, 30, PREFERRED, 0);
        let all = [uhd, m(1920, 1080, 60, 0, INTERLACE), m(1920, 1080, 50, 0, 0), m(1920, 1080, 60, 0, 0)];
        let c = choose(&all).unwrap();
        assert_eq!((c.h[0], c.vrefresh, c.flags), (1920, 60, 0));
        assert_eq!(choose(&all[..2]).unwrap().h[0], 3840);
        assert!(choose(&[]).is_none());
    }
}
