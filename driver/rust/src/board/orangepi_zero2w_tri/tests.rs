// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The probe's stages against the G31 model (`gpu::mali::jm::mock`): its page
//! tables walked from memory, its job slots running the chains. The triangle's
//! two jobs are decoded with the frame walker of tools/mali/panfrost, read
//! through the page tables: every descriptor they reach, and every address a
//! descriptor names with the bytes behind it, must be inside the one mapped
//! buffer it belongs to. Then the model stores what the board's GPU stored
//! under Linux, so that the comparison runs.

use super::*;
use crate::gpu::mali::jm::mock::{Access, JmGpu, BASE};
use crate::gpu::mali::jm::{probe, JmProbe, JOB_TYPE_FRAGMENT, JOB_TYPE_INDEXED_VERTEX};
use crate::gpu::mali::pgtable::ENTRIES;
use std::cell::RefCell;
use std::rc::Rc;

/// tools/mali/panfrost's decoder of an arch-7 frame.
#[allow(dead_code)]
#[path = "../../../../../tools/mali/panfrost/src/jm_walk.rs"]
pub(in crate::board) mod jm_walk;

const PA: u64 = 0x4100_0000;
const LPAE: Plan = Plan { format: PtFormat::MaliLpae, last_stage: 5 };

/// A change of the tables, and of the picture, a test makes.
type Spoil = fn(&JmGpu);
type Draw = fn(&mut Vec<u8>);

/// The probe's image over the model.
struct Image<'a> {
    g: &'a JmGpu,
    steps: Vec<u32>,
    log: Vec<String>,
    /// Stores since the last barrier; the model has no write buffer, so the
    /// tests check that none is pending when a step runs a job.
    pending: bool,
    /// Run after the tables are built, on the arena in the model's memory.
    spoil: Option<Spoil>,
}

impl<'a> Image<'a> {
    fn new(g: &'a JmGpu) -> Image<'a> {
        Image { g, steps: vec![], log: vec![], pending: false, spoil: None }
    }
    fn text(&self) -> String {
        self.log.join("\n")
    }
    /// The bytes the log takes in the console, each line with the image's
    /// prefix ("opi_gpu_tri: ") and its CR LF.
    fn console_bytes(&self) -> usize {
        self.log.iter().map(|l| l.len() + 13 + 2).sum()
    }
}

impl Host for Image<'_> {
    fn step(&mut self, step: u32) {
        assert!(!(self.pending && matches!(step, 32 | 42 | 52)), "step {step} with a store before its barrier");
        self.steps.push(step);
    }
    fn line(&mut self, line: &str) {
        self.log.push(line.into());
    }
    fn delay_us(&mut self, _: u32) {}
    fn barrier(&mut self) {
        self.pending = false;
    }
    fn fill(&mut self, at: usize, len: usize, byte: u8) {
        self.pending = true;
        assert!(at + len <= ARENA_BYTES);
        self.g.load(PA + at as u64, &vec![byte; len]);
    }
    fn write(&mut self, at: usize, bytes: &[u8]) {
        self.pending = true;
        assert!(at + bytes.len() <= ARENA_BYTES);
        self.g.load(PA + at as u64, bytes);
    }
    fn read(&mut self, at: usize, out: &mut [u8]) {
        assert!(at + out.len() <= ARENA_BYTES);
        out.copy_from_slice(&self.g.peek(PA + at as u64, out.len()));
    }
    fn tables(&mut self, build: &mut dyn FnMut(&mut [Table])) {
        self.pending = true;
        let mut pages = vec![[0u64; ENTRIES]; TABLE_PAGES];
        build(&mut pages);
        let bytes: Vec<u8> = pages.iter().flatten().flat_map(|d| d.to_le_bytes()).collect();
        self.g.load(PA + TABLES_AT as u64, &bytes);
        if let Some(f) = self.spoil {
            f(self.g);
        }
    }
}

/// `len` bytes at `va` are mapped for `access`, and inside one buffer.
fn reach(g: &JmGpu, as_nr: u32, what: &str, va: u64, len: u64, access: Access) -> Result<(), (u32, u64)> {
    let mut at = va & !(PAGE - 1);
    while at < va + len.max(1) {
        g.translate(as_nr, at.max(va), access).map_err(|s| (s, at.max(va)))?;
        at += PAGE;
    }
    let (name, off) = place(va);
    let (_, _, _, size, _) = MAPS.into_iter().find(|m| m.0 == name).unwrap_or_else(|| panic!("{what}: {va:#x}"));
    assert!(off + len <= size as u64, "{what}: {va:#x} +{len:#x} leaves {name}");
    Ok(())
}

/// The value of the line `path: value`.
fn number(lines: &[String], path: &str) -> u64 {
    let v = lines.iter().find_map(|l| l.strip_prefix(path)?.strip_prefix(": ")).unwrap_or_else(|| panic!("no {path}"));
    v.parse().unwrap_or_else(|_| panic!("{path}: {v}"))
}

/// Every descriptor the chain at `head` reaches decodes, all of them in the
/// descriptor buffer, and every address in one is mapped, inside one buffer,
/// for what the GPU does there. The number of address fields.
fn check_chain(g: &JmGpu, as_nr: u32, head: u64) -> Result<usize, (u32, u64)> {
    let mut mem = jm_walk::Memory::new();
    mem.add(frame::DESC_VA, g.read_va(as_nr, frame::DESC_VA, frame::DESC_SIZE)?);
    let (lines, addresses) = jm_walk::walk_addresses(&[(head, &mem)]);
    let bad: Vec<_> = lines.iter().filter(|l| l.contains("/missing") || l.contains("/why")).collect();
    assert!(bad.is_empty(), "{bad:?}");
    let mut n = 0;
    for (path, name) in lines.iter().filter_map(|l| l.split_once(": @")) {
        let va = *addresses.iter().find(|a| a.1 == name).unwrap_or_else(|| panic!("{path}: @{name}")).0;
        let (dir, leaf) = path.rsplit_once('/').unwrap();
        n += 1;
        match leaf {
            // a program: executed, from the code page
            "shader" | "secondary_shader" => reach(g, as_nr, path, va, 16, Access::Execute)?,
            // the render target: written whole
            "base" if path.contains("writeback_buffer") => {
                let bytes = number(&lines, &format!("{dir}/row_stride")) * frame::HEIGHT as u64;
                reach(g, as_nr, path, va, bytes, Access::Write)?;
            }
            "base" => reach(g, as_nr, path, va, number(&lines, &format!("{dir}/size")), Access::Write)?,
            // the heap's end, exclusive
            "top" => reach(g, as_nr, path, va - 1, 1, Access::Write)?,
            // a varying or vertex buffer; a uniform buffer has its entries
            // read by the walker itself
            "pointer" if lines.iter().any(|l| l.starts_with(&format!("{dir}/size: "))) => {
                let access = if path.contains("/varyings/") { Access::Write } else { Access::Read };
                reach(g, as_nr, path, va, number(&lines, &format!("{dir}/size")), access)?;
            }
            _ => reach(g, as_nr, path, va, 1, Access::Read)?,
        }
    }
    Ok(n)
}

/// The picture as the target's bytes.
fn picture() -> Vec<u8> {
    let mut rgb = frame::PICTURE_RGB.chunks(3);
    let mut out = vec![];
    for (from, to) in frame::PICTURE_ROWS {
        for x in 0..frame::WIDTH as u8 {
            match (from..to).contains(&x) {
                true => out.extend_from_slice(&[rgb.next().unwrap(), &[255]].concat()),
                false => out.extend_from_slice(&frame::CLEAR),
            }
        }
    }
    out
}

/// The board as `jm::probe` leaves it, its two triangle jobs checked and
/// drawn; how many addresses each named.
fn board(draw: impl Fn(&mut Vec<u8>) + 'static) -> (JmGpu, Rc<RefCell<Vec<usize>>>) {
    let mut g = JmGpu::g31(2, PA, ARENA_BYTES);
    let named = Rc::new(RefCell::new(vec![]));
    let seen = named.clone();
    g.other_job = Some(Box::new(move |g, as_nr, va, job_type| {
        seen.borrow_mut().push(check_chain(g, as_nr, va)?);
        match job_type {
            JOB_TYPE_INDEXED_VERTEX => {
                g.write_va(as_nr, frame::POSITIONS_VA, &[0x41; 48])?;
                g.write_va(as_nr, frame::HEAP_VA + 0x1000, &[1; 64])
            }
            JOB_TYPE_FRAGMENT => {
                let mut p = picture();
                draw(&mut p);
                g.write_va(as_nr, frame::TARGET_VA, &p)
            }
            t => panic!("job type {t}"),
        }
    }));
    let mut p = JmProbe::default();
    probe(&g, BASE, &mut |_| {}, &mut p).unwrap();
    (g, named)
}

#[test]
fn the_three_stages_pass_in_both_formats() {
    for format in [PtFormat::MaliLpae, PtFormat::Aarch64_4k] {
        let (g, named) = board(|_| {});
        let mut h = Image::new(&g);
        assert_eq!(run(&g, BASE, PA, &Plan { format, last_stage: 5 }, &mut h), Ok(()), "{}", h.text());
        assert_eq!(h.steps, [31, 32, 33, 34, 41, 42, 43, 51, 52, 53, 54]);
        // slot, header, type: the value, then slot 1 before slot 0
        assert_eq!(
            *g.ran.borrow(),
            [
                (1, JOB_VA, jm::JOB_TYPE_WRITE_VALUE),
                (1, frame::VERTEX_TILER_JOB, JOB_TYPE_INDEXED_VERTEX),
                (0, frame::FRAGMENT_JOB, JOB_TYPE_FRAGMENT)
            ]
        );
        let named = named.borrow();
        assert!(named.len() == 2 && named.iter().all(|&n| n > 5), "the walker saw {named:?} addresses");
        let t = h.text();
        for want in ["stage 3 PASS", "stage 4 PASS", "stage 5 PASS", "0 pixels differ", "centre [49, 87, 118, 255]"] {
            assert!(t.contains(want), "{want}: {t}");
        }
        assert!(t.contains("corners [[64, 128, 192, 0], [64, 128, 192, 0], [64, 128, 192, 0], [64, 128, 192, 0]]"));
        assert!(h.log.iter().all(|l| l.len() < 240), "a line was cut");
    }
}

#[test]
fn a_build_stops_after_its_last_stage() {
    for (last_stage, steps) in [(3, 4), (4, 7)] {
        let (g, _) = board(|_| {});
        let mut h = Image::new(&g);
        assert_eq!(run(&g, BASE, PA, &Plan { last_stage, ..LPAE }, &mut h), Ok(()));
        assert_eq!(h.steps.len(), steps);
        assert!(h.log.last().unwrap().starts_with(&format!("stage {last_stage} PASS")), "{}", h.text());
    }
}

/// The buffers do not overlap, in the VA space or in the arena, and the
/// tables' pages are enough.
#[test]
fn the_layout_is_sound() {
    let mut vas: Vec<_> = MAPS.iter().map(|m| (m.1, m.1 + m.3 as u64)).collect();
    vas.sort();
    // unmapped space between any two, so that a pointer past a buffer faults
    assert!(vas.windows(2).all(|w| w[0].1 + PAGE <= w[1].0), "{vas:x?}");
    let mut at: Vec<_> = MAPS.iter().map(|m| (m.2, m.2 + m.3)).collect();
    at.sort();
    assert!(at[0].0 == TABLE_PAGES * PAGE as usize && at.windows(2).all(|w| w[0].1 == w[1].0), "{at:x?}");
    assert_eq!(at.last().unwrap().1, ARENA_BYTES);
    assert!(MAPS.iter().all(|m| m.1 != PA + m.2 as u64), "a VA that is its PA proves no translation");
    assert!(frame::DESC.len() <= frame::DESC_SIZE && frame::CODE.len() <= frame::CODE_SIZE);
    let crc = !picture().iter().fold(!0, |c, b| crc32(c, *b));
    assert_eq!(crc, frame::PICTURE_CRC32);
}

/// What the fragment job's render target descriptor says the GPU stores:
/// R8G8B8A8 in linear lines of 256 bytes, one sample, no sRGB, the channels in
/// their order (three bits each: 0, 1, 2, 3). It is the display engine's
/// XBGR8888 (`ip::sun_de33::Format`), so opi_gpu_tri_hdmi shows it in place.
#[test]
fn the_target_is_what_the_display_reads() {
    let mut mem = jm_walk::Memory::new();
    mem.add(frame::DESC_VA, frame::DESC.to_vec());
    let (lines, _) = jm_walk::walk_addresses(&[(frame::FRAGMENT_JOB, &mem)]);
    for want in [
        // v7.xml's "Color Format" and "Block Format": 19 R8G8B8A8, 2 Linear
        "writeback_format: ColorFormat(19)",
        "writeback_block_format: BlockFormat(2)",
        "writeback_msaa: Msaa(0)",
        "srgb: false",
        "swizzle: 1672",
        "writeback_buffer/row_stride: 256",
    ] {
        assert!(lines.contains(&format!("c0/j1/payload/fbd/rt/0/{want}")), "{want}: {lines:#?}");
    }
    assert_eq!(1672, 1 << 3 | 2 << 6 | 3 << 9);
}

/// tools/mali/panfrost/tri/pf_tri_g31.ppm was written from the target's last
/// line up: the target's first line, the top one on the screen, is the
/// file's last.
#[test]
fn the_screen_shows_the_ppm_upside_down() {
    let ppm = include_bytes!("../../../../../tools/mali/panfrost/tri/pf_tri_g31.ppm");
    let rgb = ppm.strip_prefix(b"P6\n64 64\n255\n").unwrap();
    let (target, line) = (picture(), 3 * frame::WIDTH);
    for (y, row) in target.chunks(frame::ROW_STRIDE).enumerate() {
        let at = (frame::HEIGHT - 1 - y) * line;
        assert!(row.chunks(4).zip(rgb[at..at + line].chunks(3)).all(|(p, q)| &p[..3] == q), "line {y}");
    }
    // red above, on the left; green on the right; blue below
    let p = |x: usize, y: usize| &target[y * frame::ROW_STRIDE + 4 * x..][..3];
    let most = |x, y, c: usize| (0..3).all(|i| i == c || p(x, y)[c] > 3 * p(x, y)[i]);
    assert!(most(7, 6, 0) && most(56, 14, 1) && most(24, 56, 2), "{:?} {:?} {:?}", p(7, 6), p(56, 14), p(24, 56));
}

/// The log of a good run and of each kind of failure, for a reader:
/// `cargo test ... prints_the_logs -- --ignored --nocapture`.
#[test]
#[ignore = "prints, checks nothing"]
fn prints_the_logs() {
    let mut runs = vec![];
    let show = |g: &JmGpu, spoil: Option<Spoil>| {
        let mut h = Image::new(g);
        h.spoil = spoil;
        let r = run(g, BASE, PA, &LPAE, &mut h);
        format!("== {r:?}, {} bytes\n{}", h.console_bytes(), h.text())
    };
    runs.push(show(&board(|_| {}).0, None));
    runs.push(show(&board(|_| {}).0, Some(|g| unmap(g, "cell"))));
    runs.push(show(&board(|_| {}).0, Some(|g| unmap(g, "target"))));
    runs.push(show(&board(|p| p[8320] ^= 1).0, None));
    let (mut g, _) = board(|_| {});
    g.hang = true;
    runs.push(show(&g, None));
    println!("{}", runs.join("\n"));
}

/// Clear the level-3 entries of the buffer `name` in the model's memory.
fn unmap(g: &JmGpu, name: &str) {
    let (_, va, _, len, _) = MAPS.into_iter().find(|m| m.0 == name).unwrap();
    for page in (va..va + len as u64).step_by(PAGE as usize) {
        let mut t = PA;
        for shift in [39, 30, 21] {
            let e = g.peek(t + ((page >> shift) & 511) * 8, 8);
            t = u64::from_le_bytes(e.try_into().unwrap()) & 0xff_ffff_f000;
        }
        g.load(t + ((page >> 12) & 511) * 8, &[0; 8]);
    }
}

/// A run whose tables lack one buffer stops at the step that first uses it,
/// and names the buffer's address.
#[test]
fn an_unmapped_buffer_is_named_in_the_log() {
    let cases: [(Spoil, u32, &str); 5] = [
        (|g| unmap(g, "job"), 42, "TRANSLATION_FAULT level 3, read, source 0x0000; address 0x2000000: job +0x0"),
        (|g| unmap(g, "cell"), 42, "TRANSLATION_FAULT level 3, write, source 0x0000; address 0x2010000: cell +0x0"),
        (|g| unmap(g, "code"), 52, "execute, source 0x0000; address 0x2200"),
        (|g| unmap(g, "heap"), 52, "write, source 0x0000; address 0x4000000: heap +0x0"),
        (|g| unmap(g, "target"), 53, "write, source 0x0000; address 0x2300000: target +0x0"),
    ];
    for (spoil, step, want) in cases {
        let (g, _) = board(|_| {});
        let mut h = Image::new(&g);
        h.spoil = Some(spoil);
        assert_eq!(run(&g, BASE, PA, &LPAE, &mut h), Err(step), "{want}: {}", h.text());
        assert!(h.text().contains(want), "{want}: {}", h.text());
        let slot = u32::from(step != 53);
        assert!(h.text().contains(&format!("{step} FAIL: slot {slot} ended with an error")), "{}", h.text());
    }
}

/// A job that never ends: stopped, named, and the registers printed.
#[test]
fn a_hung_slot_is_a_timeout() {
    let (mut g, _) = board(|_| {});
    g.hang = true;
    let mut h = Image::new(&g);
    assert_eq!(run(&g, BASE, PA, &LPAE, &mut h), Err(42));
    let t = h.text();
    for want in [
        "42 FAIL: slot 1 timed out",
        "TERMINATED",
        "no fault of the address space",
        "header: exception 0x00000000 none",
    ] {
        assert!(t.contains(want), "{want}: {t}");
    }
}

/// A target nothing drew, one drawn wrong and one off by a bit are told
/// apart, and the longest failing log fits the RAM console's zone.
#[test]
fn a_wrong_target_fails_with_its_shape() {
    let cases: [(Draw, &str); 3] = [
        (|p| p.fill(BEFORE), "4096 were not written"),
        (|p| p.chunks_mut(4).for_each(|c| c.copy_from_slice(&frame::CLEAR)), "4096 are clear, 0 were not written"),
        (|p| p[32 * 256 + 32 * 4] ^= 1, "1 pixels differ, by 1 at most"),
    ];
    for (draw, want) in cases {
        let (g, _) = board(draw);
        let mut h = Image::new(&g);
        assert_eq!(run(&g, BASE, PA, &LPAE, &mut h), Err(54));
        assert!(h.text().contains(want), "{want}: {}", h.text());
        // one zone is 1023 records of 52 bytes; Zephyr's boot lines and the
        // bring-up's take the rest (tools/probes/orangepi_zero2w/noua)
        assert!(h.console_bytes() < 16 << 10, "{} bytes", h.console_bytes());
    }
}
