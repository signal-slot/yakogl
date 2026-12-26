// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The probe's stages against the G31 model (`gpu::mali::jm::mock`): its page
//! tables walked from memory, its job slots running the job.

use super::*;
use crate::gpu::mali::jm::mock::{Access, JmGpu, BASE};
use crate::gpu::mali::jm::{probe, JmProbe};
use crate::gpu::mali::pgtable::ENTRIES;

const PA: u64 = 0x4100_0000;
const LPAE: Plan = Plan { format: PtFormat::MaliLpae, last_stage: 4 };

/// A change of the tables a test makes.
type Spoil = fn(&JmGpu);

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
        assert!(!(self.pending && matches!(step, 32 | 42)), "step {step} with a store before its barrier");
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

/// The board as `jm::probe` leaves it.
fn board() -> JmGpu {
    let g = JmGpu::g31(2, PA, ARENA_BYTES);
    let mut p = JmProbe::default();
    probe(&g, BASE, &mut |_| {}, &mut p).unwrap();
    g
}

#[test]
fn the_two_stages_pass_in_both_formats() {
    for format in [PtFormat::MaliLpae, PtFormat::Aarch64_4k] {
        let g = board();
        let mut h = Image::new(&g);
        assert_eq!(run(&g, BASE, PA, &Plan { format, last_stage: 4 }, &mut h), Ok(()), "{}", h.text());
        assert_eq!(h.steps, [31, 32, 33, 34, 41, 42, 43]);
        // slot, header, type
        assert_eq!(*g.ran.borrow(), [(1, JOB_VA, jm::JOB_TYPE_WRITE_VALUE)]);
        // what the CPU gave as data is read and not executed
        for (name, va, ..) in MAPS {
            assert!(g.translate(AS0, va, Access::Read).is_ok(), "{name}");
            assert!(g.translate(AS0, va, Access::Execute).is_err(), "{name}");
        }
        let t = h.text();
        for want in ["stage 3 PASS", "stage 4 PASS"] {
            assert!(t.contains(want), "{want}: {t}");
        }
        assert!(h.log.iter().all(|l| l.len() < 240), "a line was cut");
    }
}

#[test]
fn a_build_stops_after_its_last_stage() {
    let g = board();
    let mut h = Image::new(&g);
    assert_eq!(run(&g, BASE, PA, &Plan { last_stage: 3, ..LPAE }, &mut h), Ok(()));
    assert_eq!(h.steps.len(), 4);
    assert!(h.log.last().unwrap().starts_with("stage 3 PASS"), "{}", h.text());
    assert!(g.ran.borrow().is_empty());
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
    runs.push(show(&board(), None));
    runs.push(show(&board(), Some(|g| unmap(g, "cell"))));
    let mut g = board();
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
    let cases: [(Spoil, &str); 2] = [
        (|g| unmap(g, "job"), "TRANSLATION_FAULT level 3, read, source 0x0000; address 0x2000000: job +0x0"),
        (|g| unmap(g, "cell"), "TRANSLATION_FAULT level 3, write, source 0x0000; address 0x2010000: cell +0x0"),
    ];
    for (spoil, want) in cases {
        let g = board();
        let mut h = Image::new(&g);
        h.spoil = Some(spoil);
        assert_eq!(run(&g, BASE, PA, &LPAE, &mut h), Err(42), "{want}: {}", h.text());
        assert!(h.text().contains(want), "{want}: {}", h.text());
        assert!(h.text().contains("42 FAIL: slot 1 ended with an error"), "{}", h.text());
    }
}

/// A job that never ends: stopped, named, and the registers printed.
#[test]
fn a_hung_slot_is_a_timeout() {
    let mut g = board();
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
