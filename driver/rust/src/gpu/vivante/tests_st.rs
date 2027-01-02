// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Host tests of the paths the Zephyr samples `gc_fence` and `gc_clear`
//! drive through `ffi::vivante` (identify, reset, hw init, the MMU, the
//! ring, a submit with its event, the interrupt), on the model bus with the
//! STM32MP257F's identity registers (model 0x8000, revision 0x6205, product
//! 0x80003, eco 0, customer 0x15; issue #1281) instead of the i.MX8MP's. The
//! carveout runs
//! at the i.MX8MP's base and at the DK's `gpu-reserved` area (0xfa800000).
//!
//! The model holds registers only; it does not execute a command stream.
//! [`FrontEnd`] is this file's stand-in for the GPU: from the ring's first
//! word it follows the LINKs the driver wrote, applies the LOAD_STATEs the
//! resolve engine needs, fills the window on the RS kick and raises the
//! EVENT's bit in INTR_ACKNOWLEDGE. A wrong LINK or event word shows as a
//! stream that never reaches the kick, the event or the idle loop.

use super::regs::*;
use super::*;
use crate::errno::*;
use crate::mmio::Mmio;
use crate::model::{Access, Model, TestEnv, GC};

const CLOCK_HZ: u32 = 800_000_000;
const CARVEOUT: usize = 8 * 1024 * 1024;
/// Physical bases: the i.MX8MP's carveout and the DK's `gpu-reserved` area.
const BASE_IMX8MP: u64 = 0x5800_0000;
const BASE_STM32MP257F: u64 = 0xfa80_0000;

// The resolve engine's registers (rnndb state_3d.xml.h), repeated here on
// purpose so a wrong constant in the driver cannot agree with itself.
const SYNC_RECIPIENT_RA: u32 = 5;
const RS_KICKER: u32 = 0x1600;
const RS_DEST_STRIDE: u32 = 0x1614;
const RS_WINDOW_SIZE: u32 = 0x1620;
const RS_CLEAR_CONTROL: u32 = 0x163c;
const RS_FILL_VALUE: u32 = 0x1640;
const RS_PIPE_DEST_ADDR: u32 = 0x16e0;

/// A zeroed, 8-byte aligned carveout.
struct Carveout(Vec<u64>);

/// The ST row's identity registers on top of the i.MX8MP's scenario (the
/// feature words and the build date are not part of the row).
pub(super) fn poke_st_identity(m: &Model) {
    for (off, v) in [
        (0x18, 0x8000_6205),
        (0x20, 0x8000),
        (0x24, 0x6205),
        (0x28, 0x2020_0129),
        (0x2c, 0x0000_1234),
        (0x30, 0x15),
        (0xa8, 0x80003),
        (0xe8, 0),
        (0x1c, 0xe068_7ca5),
        (0x34, 0xc979_9eff),
    ] {
        m.poke(GC, off, v);
    }
}

/// The GPU of a bring-up the way `gc_render_init` leaves it: identified,
/// reset, initialised, MMU on, ring running.
struct Bringup {
    m: Model,
    e: TestEnv,
    id: Box<GcIdentity>,
    _carveout: Carveout,
    c: GcCore,
}

fn bring_up(phys: u64) -> Bringup {
    let m = Model::new();
    let e = TestEnv::default();
    poke_st_identity(&m);
    let regs = m.base(GC);
    let id = Box::new(hw::identify(&m, regs, &e).unwrap());
    hw::reset(&m, regs, &e, &id).unwrap();
    hw::init(&m, regs, &e);
    let mut carveout = Carveout(vec![0u64; CARVEOUT / 8]);
    let mut c = GcCore::new(regs, carveout.0.as_mut_ptr().cast(), phys, CARVEOUT);
    c.id = &*id;
    mmu::init(&mut c, &e).unwrap();
    mmu::enable(&mut c, &m, &e).unwrap();
    cmdbuf::ring_init(&mut c, &m, &e, CLOCK_HZ);
    c.event_free = EVENT_ALL;
    Bringup { m, e, id, _carveout: carveout, c }
}

/// What the stream did when the front end walked it.
#[derive(Default, Debug)]
struct Walk {
    /// Event ids raised, in order.
    events: Vec<u32>,
    /// RS kicks executed.
    kicks: u32,
    /// CL kicks executed (the flop-reset job's `CL_KICKER`).
    cl_kicks: u32,
    /// The front end reached an idle loop (a WAIT) rather than an END or a
    /// word it does not know.
    idle: bool,
}

/// The test's GPU: states by offset, the resolve engine's clear.
struct FrontEnd<'a> {
    c: &'a GcCore,
    states: std::collections::BTreeMap<u32, u32>,
}

impl FrontEnd<'_> {
    fn word(&self, gpu: u32) -> u32 {
        let off = self
            .c
            .carveout_offset(gpu)
            .unwrap_or_else(|| panic!("front end fetch at 0x{gpu:08x} outside the carveout"));
        self.c.mem().r32(off)
    }

    fn st(&self, reg: u32) -> u32 {
        self.states.get(&reg).copied().unwrap_or(0)
    }

    /// Follow the stream from the ring's first word.
    fn run(&mut self) -> Walk {
        let mut w = Walk::default();
        let mut pc = self.c.ring_gpu;
        for _ in 0..100_000 {
            let hdr = self.word(pc);
            match hdr & 0xf800_0000 {
                VIV_FE_LOAD_STATE_HEADER_OP_LOAD_STATE => {
                    let count = (hdr & VIV_FE_LOAD_STATE_HEADER_COUNT__MASK) >> VIV_FE_LOAD_STATE_HEADER_COUNT__SHIFT;
                    let reg = (hdr & VIV_FE_LOAD_STATE_HEADER_OFFSET__MASK) << VIV_FE_LOAD_STATE_HEADER_OFFSET__SHR;
                    for i in 0..count {
                        let v = self.word(pc + 4 * (1 + i));
                        self.state(reg + 4 * i, v, &mut w);
                    }
                    pc += 4 * ((1 + count + 1) & !1);
                }
                VIV_FE_NOP_HEADER_OP_NOP | VIV_FE_STALL_HEADER_OP_STALL => pc += 8,
                VIV_FE_LINK_HEADER_OP_LINK => pc = self.word(pc + 4),
                VIV_FE_WAIT_HEADER_OP_WAIT => {
                    w.idle = true;
                    return w;
                }
                _ => return w,
            }
        }
        panic!("the front end did not settle in 100000 commands");
    }

    fn state(&mut self, reg: u32, v: u32, w: &mut Walk) {
        if reg == VIVS_GL_EVENT {
            w.events.push(v & VIVS_GL_EVENT_EVENT_ID__MASK);
        }
        self.states.insert(reg, v);
        if reg == flop_reset::VIVS_CL_KICKER {
            w.cl_kicks += 1;
        }
        if reg == RS_KICKER {
            w.kicks += 1;
            self.resolve_clear();
        }
    }

    /// The resolve engine with a fill value: `RS_WINDOW_SIZE` pixels of
    /// `RS_DEST_STRIDE` bytes a row, from `RS_PIPE_DEST_ADDR(0)`.
    fn resolve_clear(&self) {
        assert_eq!(self.st(RS_CLEAR_CONTROL) >> 16, 0xffff, "clear mask");
        let (width, height) = (self.st(RS_WINDOW_SIZE) & 0xffff, self.st(RS_WINDOW_SIZE) >> 16);
        assert_eq!(width % 16, 0, "the resolve engine aborts on a width that is not a multiple of 16");
        let (stride, dest) = (self.st(RS_DEST_STRIDE), self.st(RS_PIPE_DEST_ADDR));
        let mem = self.c.mem();
        let base = self.c.carveout_offset(dest).expect("resolve destination outside the carveout");
        for y in 0..height as usize {
            for x in 0..width as usize {
                mem.w32(base + y * stride as usize + x * 4, self.st(RS_FILL_VALUE));
            }
        }
    }
}

impl Bringup {
    /// Claim an event, submit the buffer at `cmd_gpu`, let the GPU run the
    /// ring and take its interrupt.
    fn submit_and_retire(&mut self, cmd_gpu: u32, cmd_bytes: u32, fence: u32) -> (Walk, irq::Handled) {
        let event = irq::claim(&mut self.c, fence).unwrap().expect("a free event");
        let s = GcSubmit { cmd_gpu, cmd_bytes, flags: submit::FLUSH_COLOR | submit::FLUSH_DEPTH | submit::FLUSH_TEX };
        cmdbuf::ring_submit(&mut self.c, &self.e, &s, event, fence, CLOCK_HZ).unwrap();
        let walk = FrontEnd { c: &self.c, states: Default::default() }.run();
        for &ev in &walk.events {
            // the event reaches INTR_ACKNOWLEDGE as its bit
            self.m.poke(GC, VIVS_HI_INTR_ACKNOWLEDGE, self.m.peek(GC, VIVS_HI_INTR_ACKNOWLEDGE) | 1 << ev);
        }
        let h = irq::handle(&mut self.c, &self.m, 1000);
        (walk, h)
    }

    /// Carveout offset and GPU address of `byte` into the pool.
    fn pool(&self, byte: usize) -> (usize, u32) {
        (OFF_POOL + byte, (self.c.carveout_phys + (OFF_POOL + byte) as u64) as u32)
    }
}

#[test]
fn identify_gives_the_st_row_with_16_streams() {
    for phys in [BASE_IMX8MP, BASE_STM32MP257F] {
        let b = bring_up(phys);
        let id = &*b.id;
        assert!(id.from_table, "the ST registers are in the table");
        assert_eq!((id.model, id.revision, id.product_id, id.eco_id), (0x8000, 0x6205, 0x80003, 0));
        assert_eq!(id.stream_count, 16, "streams");
        assert_eq!(id.stream_count, hw::DB_STM32MP257F.streams);
        assert!(id.secure_ahb);
        // hw init wrote what it reads back: every event and both error bits
        assert_eq!(b.m.peek(GC, VIVS_HI_INTR_ENBL), 0xffff_ffff);
        assert!(b.c.mmu_on && b.c.fe_running);
    }
}

#[test]
fn reset_and_init_say_the_gc_diag_lines_on_the_st_identity() {
    let b = bring_up(BASE_STM32MP257F);
    let lines = b.e.lines.borrow();
    let d: Vec<&str> = lines.iter().filter(|l| l.1.starts_with("gc diag: ")).map(|l| l.1.as_str()).collect();
    assert_eq!(d.len(), 3, "{d:?}");
    assert!(d[0].starts_with("gc diag: reset-attempt n=1 004=0x"), "{}", d[0]);
    assert!(d[1].starts_with("gc diag: after-reset 3a8=0x"), "{}", d[1]);
    assert!(d[2].starts_with("gc diag: after-init 3a8=0x"), "{}", d[2]);
}

#[test]
fn a_fence_retires_with_its_interrupt() {
    for phys in [BASE_IMX8MP, BASE_STM32MP257F] {
        let mut b = bring_up(phys);
        // gc_fence: 64 bytes of NOPs
        let (off, gpu) = b.pool(0);
        let mem = b.c.mem();
        for i in 0..16 {
            mem.w32(off + i * 4, VIV_FE_NOP_HEADER_OP_NOP);
        }
        let (walk, h) = b.submit_and_retire(gpu, 64, 1);
        assert!(walk.idle, "the stream ran back to the idle loop: {walk:?}");
        assert_eq!(walk.events.len(), 1);
        assert!(h.ours && h.freed == 1, "{h:?}");
        assert_eq!(b.c.fence_done(), 1, "base {phys:#x}");
        assert_eq!(b.c.event_free, EVENT_ALL, "the event is free again");
        assert_eq!(b.c.irq_errors, 0);
        // the next fence rides the re-armed ring
        let (walk, h) = b.submit_and_retire(gpu, 64, 2);
        assert!(walk.idle && h.ours);
        assert_eq!(b.c.fence_done(), 2);
    }
}

const WIDTH: u32 = 256;
const HEIGHT: u32 = 128;
const POISON: u32 = 0x00a5_5a3c;

/// `gc_draw_clear`'s stream (gc_draw.c, the states the resolve engine
/// needs), built with the kernel side's own encoder.
fn build_clear(b: &Bringup, argb: u32, target: u32) -> (u32, u32) {
    let (off, gpu) = b.pool(0);
    let mem = b.c.mem();
    let mut c = cmd::Cmd::new(&mem, off, gpu, 128);
    c.state(VIVS_GL_FLUSH_CACHE, VIVS_GL_FLUSH_CACHE_COLOR | VIVS_GL_FLUSH_CACHE_DEPTH);
    c.stall(SYNC_RECIPIENT_RA, SYNC_RECIPIENT_PE);
    c.state(RS_DEST_STRIDE, WIDTH * 4);
    c.state(RS_PIPE_DEST_ADDR, target);
    c.state(RS_WINDOW_SIZE, HEIGHT << 16 | WIDTH);
    c.state(RS_CLEAR_CONTROL, 0xffff << 16 | 1);
    c.state_multi(RS_FILL_VALUE, &[argb; 4]);
    c.state(RS_KICKER, 0xbeeb_beeb);
    c.stall(SYNC_RECIPIENT_RA, SYNC_RECIPIENT_PE);
    c.align8();
    (gpu, c.n * 4)
}

#[test]
fn a_clear_reads_back_through_the_resolve_engine_with_0_wrong_pixels() {
    for phys in [BASE_IMX8MP, BASE_STM32MP257F] {
        let mut b = bring_up(phys);
        let (t_off, t_gpu) = b.pool(0x10000);
        let mem = b.c.mem();
        let guard = 2 * WIDTH as usize; // two guard rows after the target
        let pixels = (WIDTH * HEIGHT) as usize;
        for i in 0..pixels + guard {
            mem.w32(t_off + i * 4, POISON);
        }
        for (n, colour) in [(1u32, 0xff12_3456u32), (2, 0x0065_4321)] {
            let (gpu, bytes) = build_clear(&b, colour, t_gpu);
            let (walk, h) = b.submit_and_retire(gpu, bytes, n);
            assert_eq!(walk.kicks, 1, "the stream reaches the resolve engine's kick");
            assert!(walk.idle && h.ours);
            assert_eq!(b.c.fence_done(), n);
            let wrong = (0..pixels).filter(|&i| mem.r32(t_off + i * 4) != colour).count();
            let wrong_guard = (pixels..pixels + guard).filter(|&i| mem.r32(t_off + i * 4) != POISON).count();
            assert_eq!((wrong, wrong_guard), (0, 0), "clear {n} at base {phys:#x}");
        }
    }
}

#[test]
fn a_submit_outside_the_carveout_is_refused_on_the_st_identity() {
    let mut b = bring_up(BASE_STM32MP257F);
    let s = GcSubmit { cmd_gpu: BASE_IMX8MP as u32, cmd_bytes: 64, flags: 0 };
    assert_eq!(cmdbuf::ring_submit(&mut b.c, &b.e, &s, 0, 1, CLOCK_HZ), Err(-EFAULT));
}

/* ---- the PPU flop reset at every ring init (hw::HwOptions::flop_reset) ---- */

const OFF: hw::HwOptions = hw::HwOptions {
    ahb_reset_release: false,
    flop_reset: false,
    sh_eu_cg_off: false,
    clock_gate_part: None,
    st_vendor_setup: hw::StVendorSetup::Off,
};
const ON: hw::HwOptions = hw::HwOptions { flop_reset: true, ..OFF };

/// The words of the ring where the job's segment starts (right after the
/// first idle loop) and where its new idle loop is.
const JOB_AT: u32 = cmdbuf::IDLE_LOOP_WORDS;
const JOB_WAIT: u32 = JOB_AT + flop_reset::COMMAND_WORDS as u32;

/// The address the front end is at once it is back in its idle loop after
/// the job: the model does not run the ring, so the test puts it in
/// FE_DMA_ADDRESS, as the GPU would.
fn job_done_at(phys: u64) -> u32 {
    (phys + OFF_RING as u64) as u32 + JOB_WAIT * 4
}

/// What one bring-up did: the GC accesses of reset, init, MMU and ring init,
/// those of the ring init alone, its result, and the carveout's bytes.
struct Run {
    b: Bringup,
    all: Vec<Access>,
    ring: Vec<Access>,
    rc: Result<(), i32>,
    bytes: Vec<u64>,
}

/// What IDLE_STATE reads while the front end spins in the ring's WAIT/LINK
/// loop with nothing else to do: FE busy, every other module idle, AXI_LP
/// clear -- the DK console's `fe: not idle after 100 ms (IDLE_STATE
/// 0x7ffffffe)` after the flop-reset job (dk-deqp-rerun's driver-option
/// arm). The MMU's PTA-config stream ends in END, so the FE is idle (the
/// model's default answer) until the ring starts.
const FE_IN_WAIT: u32 = 0x7fff_fffe;

/// A bring-up as `gc_render_init_dev` does it, on the ST identity or the
/// GC7000UL's, with `opts`. `ring_init_with` stands in for `yd_gc_ring_init`
/// when `with` is true, the old `ring_init` otherwise (the "before").
/// IDLE_STATE reads [`FE_IN_WAIT`] from the ring init on.
fn bring_up_opts(phys: u64, st: bool, opts: hw::HwOptions, with: bool, dma: Option<u32>) -> Run {
    bring_up_idle(phys, st, opts, with, dma, FE_IN_WAIT)
}

/// [`bring_up_opts`] with IDLE_STATE reading `idle` from the ring init on.
fn bring_up_idle(phys: u64, st: bool, opts: hw::HwOptions, with: bool, dma: Option<u32>, idle: u32) -> Run {
    let m = Model::new();
    let e = TestEnv::default();
    if st {
        poke_st_identity(&m);
    } else {
        super::tests::poke_identity(&m);
    }
    if let Some(a) = dma {
        m.poke(GC, VIVS_FE_DMA_ADDRESS, a);
    }
    let regs = m.base(GC);
    let id = Box::new(hw::identify(&m, regs, &e).unwrap());
    m.clear_log();
    if with {
        hw::reset_with(&m, regs, &e, &id, opts).unwrap();
        hw::init_with(&m, regs, &e, opts);
    } else {
        hw::reset(&m, regs, &e, &id).unwrap();
        hw::init(&m, regs, &e);
    }
    let mut carveout = Carveout(vec![0u64; CARVEOUT / 8]);
    let mut c = GcCore::new(regs, carveout.0.as_mut_ptr().cast(), phys, CARVEOUT);
    c.id = &*id;
    mmu::init(&mut c, &e).unwrap();
    mmu::enable(&mut c, &m, &e).unwrap();
    m.set_gc_idle_state(Some(idle));
    let before = m.accesses().len();
    let rc = if with {
        cmdbuf::ring_init_with(&mut c, &m, &e, CLOCK_HZ, opts)
    } else {
        cmdbuf::ring_init(&mut c, &m, &e, CLOCK_HZ);
        Ok(())
    };
    c.event_free = EVENT_ALL;
    let all = gc_only(m.accesses());
    let ring = gc_only(m.accesses()[before..].to_vec());
    let bytes = carveout.0.clone();
    Run { b: Bringup { m, e, id, _carveout: carveout, c }, all, ring, rc, bytes }
}

fn gc_only(a: Vec<Access>) -> Vec<Access> {
    a.into_iter().filter(|x| matches!(x, Access::R(GC, ..) | Access::W(GC, ..))).collect()
}

fn writes(a: &[Access]) -> Vec<(u32, u32)> {
    a.iter()
        .filter_map(|x| match x {
            Access::W(_, o, v) => Some((*o, *v)),
            Access::R(..) => None,
        })
        .collect()
}

fn ring_words(c: &GcCore, from: u32, n: u32) -> Vec<u32> {
    (from..from + n).map(|i| c.mem().r32(OFF_RING + i as usize * 4)).collect()
}

fn flop_lines(e: &TestEnv) -> usize {
    e.lines.borrow().iter().filter(|l| l.1.starts_with("flop reset: ")).count()
}

#[test]
fn flop_reset_is_off_by_default() {
    assert_eq!(hw::HwOptions::default(), OFF);
    assert!(!hw::flop_reset_applies(&GcIdentity { model: 0x8000, revision: 0x6205, ..Default::default() }, OFF));
    assert!(hw::flop_reset_applies(&GcIdentity { model: 0x8000, revision: 0x6205, ..Default::default() }, ON));
    // the GC7000UL, and the ST model at another revision, never
    assert!(!hw::flop_reset_applies(&GcIdentity { model: 0x7000, revision: 0x6204, ..Default::default() }, ON));
    assert!(!hw::flop_reset_applies(&GcIdentity { model: 0x8000, revision: 0x6204, ..Default::default() }, ON));
}

/// Off on both identities, and on with the GC7000UL's identity: every GC
/// access (reset, init, MMU, ring init) and every byte of the carveout are
/// what the functions without options gave before the option existed.
#[test]
fn flop_reset_off_or_on_the_gc7000_leaves_mmio_and_memory_byte_equal() {
    for phys in [BASE_IMX8MP, BASE_STM32MP257F] {
        for (st, opts) in [(false, OFF), (true, OFF), (false, ON)] {
            let before = bring_up_opts(phys, st, OFF, false, None);
            let now = bring_up_opts(phys, st, opts, true, None);
            let what = format!("st {st} {opts:?} base {phys:#x}");
            assert_eq!(now.rc, Ok(()), "{what}");
            assert_eq!(now.all, before.all, "{what}: every GC access");
            assert!(now.bytes == before.bytes, "{what}: the carveout, byte for byte");
            assert_eq!(now.b.c.ring_pos, cmdbuf::IDLE_LOOP_WORDS, "{what}");
            assert_eq!(now.b.c.wait_pos, 0, "{what}");
            assert_eq!(flop_lines(&now.b.e), 0, "{what}");
            let walk = FrontEnd { c: &now.b.c, states: Default::default() }.run();
            assert!(walk.idle && walk.cl_kicks == 0, "{what}: {walk:?}");
            // the ring is the one idle loop, and the ring init waits on nothing
            let ring_gpu = (phys + OFF_RING as u64) as u32;
            let wait = VIV_FE_WAIT_HEADER_OP_WAIT | cmdbuf::wait_cycles(CLOCK_HZ);
            assert_eq!(ring_words(&now.b.c, 0, 6), [wait, 0, 0x4000_0002, ring_gpu, 0, 0], "{what}");
            assert!(!now.ring.iter().any(|a| matches!(a, Access::R(_, VIVS_HI_IDLE_STATE, _))), "{what}");
        }
    }
}

/// On with the ST identity: the ring init writes the registers it always
/// wrote and no other; the ring holds the idle loop turned into a LINK to
/// exactly the job's words, then a new idle loop; the buffers hold the input
/// image and the instructions at OFF_FLOP_RESET; the wait reads only
/// FE_DMA_ADDRESS and IDLE_STATE. Then a client's fence retires as before.
#[test]
fn flop_reset_on_the_st_identity_runs_exactly_the_job_after_ring_init() {
    for phys in [BASE_IMX8MP, BASE_STM32MP257F] {
        let off = bring_up_opts(phys, true, OFF, true, None);
        let mut on = bring_up_opts(phys, true, ON, true, Some(job_done_at(phys)));
        assert_eq!(on.rc, Ok(()));
        assert_eq!(writes(&on.all), writes(&off.all), "no register write added");
        let n = off.ring.len();
        assert_eq!(on.ring[..n], off.ring[..], "ring_init's own accesses first, unchanged");
        assert!(
            on.ring[n..]
                .iter()
                .all(|a| matches!(a, Access::R(_, o, _) if *o == VIVS_FE_DMA_ADDRESS || *o == VIVS_HI_IDLE_STATE)),
            "after them, the wait's reads alone: {:x?}",
            &on.ring[n..]
        );

        let c = &on.b.c;
        let ring_gpu = (phys + OFF_RING as u64) as u32;
        let base = (phys + OFF_FLOP_RESET as u64) as u32;
        let buffers = flop_reset::FlopResetBuffers { input: base, output: base + 384, shader: base + 768 };
        assert_eq!(cmdbuf::flop_reset_buffers(c), buffers);
        let job = flop_reset::flop_reset_job(buffers, flop_reset::PPU_ENCODING_GALCORE);
        // the first idle loop's WAIT is now a LINK over the whole segment
        let seg_words = flop_reset::COMMAND_WORDS as u32 + cmdbuf::IDLE_LOOP_WORDS;
        assert_eq!(ring_words(c, 0, 2), [cmd::link_header(seg_words / 2), ring_gpu + JOB_AT * 4]);
        assert_eq!(ring_words(c, 2, 2), [0x4000_0002, ring_gpu], "the old LINK stays");
        assert_eq!(ring_words(c, JOB_AT, flop_reset::COMMAND_WORDS as u32), job.commands);
        let wait = off.b.c.mem().r32(OFF_RING);
        assert_eq!(ring_words(c, JOB_WAIT, 4), [wait, 0, 0x4000_0002, ring_gpu + JOB_WAIT * 4], "a new idle loop");
        assert_eq!((c.wait_pos, c.ring_pos), (JOB_WAIT, JOB_WAIT + 4));
        let mem = c.mem();
        let buf =
            |at: usize, words: usize| (0..words).map(|i| mem.r32(OFF_FLOP_RESET + at + i * 4)).collect::<Vec<_>>();
        assert_eq!(buf(0, 96), flop_reset::INPUT_IMAGE);
        assert_eq!(buf(384, 96), [0; 96], "the output is not written");
        assert_eq!(buf(768, 16), job.instructions);
        // nothing else in the carveout moved
        let at = |w: usize| w * 8;
        let changed: Vec<usize> = (0..on.bytes.len()).filter(|&i| on.bytes[i] != off.bytes[i]).map(at).collect();
        let in_ring = |o: usize| (OFF_RING..OFF_RING + (JOB_WAIT as usize + 4) * 4).contains(&o);
        let in_bufs = |o: usize| (OFF_FLOP_RESET..OFF_FLOP_RESET + flop_reset::TOTAL_BYTES).contains(&o);
        assert!(changed.iter().all(|&o| in_ring(o) || in_bufs(o)), "{changed:x?}");

        // the front end's walk from the ring's first word: the job once,
        // then the idle loop
        let walk = FrontEnd { c, states: Default::default() }.run();
        assert!(walk.idle, "{walk:?}");
        assert_eq!((walk.cl_kicks, walk.events.len()), (1, 0));
        assert_eq!(flop_lines(&on.b.e), 1);

        // a client's work rides the ring after it
        let (off_p, gpu) = on.b.pool(0);
        for i in 0..16 {
            on.b.c.mem().w32(off_p + i * 4, VIV_FE_NOP_HEADER_OP_NOP);
        }
        let (walk, h) = on.b.submit_and_retire(gpu, 64, 1);
        assert!(walk.idle && h.ours && walk.events.len() == 1, "{walk:?} {h:?}");
        assert_eq!(walk.cl_kicks, 1, "the job ran once, before the client's");
        assert_eq!(on.b.c.fence_done(), 1);
    }
}

/// The bus the recovery test runs on: the model, with FE_DMA_ADDRESS as the
/// front end would drive it. A core reset leaves it at the end of the MMU's
/// PTA-config stream ([`FollowDma::reset`]; the model alone keeps whatever
/// was last poked); starting the ring ([`FE_COMMAND_ADDRESS`] written with
/// the ring's address) sends it through the job, so the first two reads (one
/// `rd_fe`) see it inside the job and every later one back in the new idle
/// loop at [`job_done_at`]. A front end that never leaves the PTA stream, or
/// a wait that does not poll until the loop, shows in `dma_reads`.
struct FollowDma<'a> {
    m: &'a Model,
    pta_end: u32,
    ring: u32,
    done: u32,
    dma: std::cell::Cell<u32>,
    after_start: std::cell::Cell<Option<u32>>,
    dma_reads: std::cell::Cell<u32>,
}

impl FollowDma<'_> {
    fn reset(&self) {
        self.dma.set(self.pta_end);
        self.after_start.set(None);
        self.dma_reads.set(0);
    }
}

impl Mmio for FollowDma<'_> {
    fn read32(&self, addr: usize) -> u32 {
        if addr == self.m.base(GC) + VIVS_FE_DMA_ADDRESS as usize {
            self.dma_reads.set(self.dma_reads.get() + 1);
            if let Some(n) = self.after_start.get() {
                self.after_start.set(Some(n + 1));
                self.dma.set(if n < 2 { self.ring + JOB_AT * 4 } else { self.done });
            }
            return self.dma.get();
        }
        self.m.read32(addr)
    }
    fn write32(&self, addr: usize, val: u32) {
        if addr == self.m.base(GC) + VIVS_FE_COMMAND_ADDRESS as usize && val == self.ring {
            self.after_start.set(Some(0));
        }
        self.m.write32(addr, val)
    }
    fn read8(&self, addr: usize) -> u8 {
        self.m.read8(addr)
    }
    fn write8(&self, addr: usize, val: u8) {
        self.m.write8(addr, val)
    }
}

/// Every ring init runs it: the bring-up's (power-on), a power cycle's
/// (`gc_reinit`: reset, hw init, MMU enable, ring init) and a recovery's
/// (`reset_reinit`: the same after a reset) -- once each, each time before
/// the next client's work.
#[test]
fn flop_reset_runs_once_at_init_resume_and_recover() {
    let phys = BASE_STM32MP257F;
    let mut run = bring_up_opts(phys, true, ON, true, Some(job_done_at(phys)));
    assert_eq!(run.rc, Ok(()));
    let b = &mut run.b;
    let job = flop_reset::flop_reset_job(cmdbuf::flop_reset_buffers(&b.c), flop_reset::PPU_ENCODING_GALCORE);
    for (n, what) in [(1u32, "init"), (2, "resume"), (3, "recover")] {
        if n > 1 {
            // a client fence before the re-init moves the ring on
            let (off_p, gpu) = b.pool(0);
            for i in 0..16 {
                b.c.mem().w32(off_p + i * 4, VIV_FE_NOP_HEADER_OP_NOP);
            }
            let (walk, h) = b.submit_and_retire(gpu, 64, n);
            assert!(walk.idle && h.ours, "{what}: the client's fence retires");
            b.c.fe_running = false;
            b.c.mmu_on = false;
            let regs = b.c.regs;
            // the core reset clears the MMU's enable (the model keeps it)
            b.m.poke(GC, VIVS_MMUv2_SEC_CONTROL, 0);
            // the reset stops the ring and the FE goes idle; it runs the
            // END-terminated PTA-config stream, then spins in the new ring
            b.m.set_gc_idle_state(None);
            let bus = FollowDma {
                m: &b.m,
                pta_end: (phys + OFF_MMU_CMD as u64) as u32 + 8,
                ring: (phys + OFF_RING as u64) as u32,
                done: job_done_at(phys),
                dma: Default::default(),
                after_start: Default::default(),
                dma_reads: Default::default(),
            };
            hw::reset_with(&bus, regs, &b.e, &b.id, ON).unwrap();
            hw::init_with(&bus, regs, &b.e, ON);
            bus.reset();
            mmu::enable(&mut b.c, &bus, &b.e).unwrap();
            assert_eq!(bus.dma.get(), bus.pta_end, "{what}: after the reset the FE sits at the PTA stream");
            b.m.set_gc_idle_state(Some(FE_IN_WAIT));
            assert_eq!(cmdbuf::ring_init_with(&mut b.c, &bus, &b.e, CLOCK_HZ, ON), Ok(()), "{what}");
            assert_eq!(bus.dma.get(), job_done_at(phys), "{what}: the FE left the PTA stream for the ring's idle loop");
            assert!(bus.dma_reads.get() >= 4, "{what}: the wait polled until the loop, {} reads", bus.dma_reads.get());
        }
        assert_eq!(ring_words(&b.c, JOB_AT, flop_reset::COMMAND_WORDS as u32), job.commands, "{what}");
        let walk = FrontEnd { c: &b.c, states: Default::default() }.run();
        assert!(walk.idle && walk.cl_kicks == 1, "{what}: {walk:?}");
        assert_eq!(flop_lines(&b.e), n as usize, "{what}: one job per ring init");
    }
}

/// A job that does not finish: the stall dump and -ETIMEDOUT from the ring
/// init (the C's gc_ring_init fails the bring-up or the recovery), after the
/// bounded wait.
#[test]
fn flop_reset_that_does_not_finish_times_out() {
    let run = bring_up_opts(BASE_STM32MP257F, true, ON, true, None);
    assert_eq!(run.rc, Err(-ETIMEDOUT));
    let lines = run.b.e.lines.borrow();
    assert!(lines.iter().any(|l| l.1.starts_with("flop reset: the front end did not reach the idle loop")));
    assert!(lines.iter().any(|l| l.1.starts_with("ring: ")), "the stall dump");
}

/// A bring-up that fails partway, then retried (plan #548's
/// ring2-defect-study). The first `gc_render_init_dev` gets through the reset,
/// hw init, MMU and the ring init's start, and its flop-reset job does not
/// finish: the front end runs the ring and the MMU is on. A retry that does
/// not reset first, as `gc_render_init_dev` did before the fix, finds the MMU
/// on ("mmu: already enabled", the wording naming what was found and the
/// reset it needs), and `ring_init_with` refuses the running front end with
/// -EBUSY before it touches a register or a ring word. The retry as
/// `gc_render_init_dev` now runs it -- `fe_running` and `mmu_on` cleared, the
/// core reset, then hw init, MMU and ring init again -- succeeds, reads and
/// writes exactly what a first bring-up does, leaves the carveout byte for
/// byte as a first bring-up's, and runs the job once.
#[test]
fn bring_up_retried_after_a_partial_init_resets_first() {
    let phys = BASE_STM32MP257F;
    let first = bring_up_opts(phys, true, ON, true, Some(job_done_at(phys)));
    assert_eq!(first.rc, Ok(()));

    // The partial init: the job's front end never reaches the new idle loop.
    let mut run = bring_up_opts(phys, true, ON, true, None);
    assert_eq!(run.rc, Err(-ETIMEDOUT));
    let b = &mut run.b;
    assert!(b.c.fe_running && b.c.mmu_on, "the failed init left the front end running and the MMU on");
    let regs = b.c.regs;

    // The retry without a reset.
    b.m.clear_log();
    let ring_before = b._carveout.0.clone();
    mmu::enable(&mut b.c, &b.m, &b.e).unwrap();
    let rc = cmdbuf::ring_init_with(&mut b.c, &b.m, &b.e, CLOCK_HZ, ON);
    assert_eq!(rc, Err(-EBUSY), "ring init on a running front end is refused");
    assert_eq!(writes(&gc_only(b.m.accesses())), [], "no register written by the refused retry");
    assert!(b._carveout.0 == ring_before, "no ring word written by the refused retry");
    {
        let lines = b.e.lines.borrow();
        let has = |p: &str| lines.iter().any(|l| l.1.starts_with(p));
        let want = "mmu: already enabled (SEC_CONTROL.ENABLE set before this enable): no reset since the last \
                    enable, or it did not clear it; a reset is needed first";
        assert!(lines.iter().any(|l| l.1 == want), "the whole line, not cut: {lines:?}");
        assert!(has("fe: still running the ring at 0xfa844000 from an earlier init; ring init refused"), "{lines:?}");
    }

    // The retry as gc_render_init_dev runs it now: reset first.
    let lines_before = b.e.lines.borrow().len();
    b.c.fe_running = false;
    b.c.mmu_on = false;
    // the core reset clears the MMU's enable (the model keeps it) and stops
    // the ring: the FE idle, its DMA address where the job's FE would be
    b.m.poke(GC, VIVS_MMUv2_SEC_CONTROL, 0);
    b.m.set_gc_idle_state(None);
    b.m.poke(GC, VIVS_FE_DMA_ADDRESS, job_done_at(phys));
    b.m.clear_log();
    hw::reset_with(&b.m, regs, &b.e, &b.id, ON).unwrap();
    hw::init_with(&b.m, regs, &b.e, ON);
    mmu::init(&mut b.c, &b.e).unwrap();
    mmu::enable(&mut b.c, &b.m, &b.e).unwrap();
    b.m.set_gc_idle_state(Some(FE_IN_WAIT));
    assert_eq!(cmdbuf::ring_init_with(&mut b.c, &b.m, &b.e, CLOCK_HZ, ON), Ok(()));
    // The model keeps register values through the reset, so a read may
    // return what the failed init left; what is read, and every write, are
    // a first bring-up's.
    let shape = |a: &[Access]| {
        a.iter()
            .map(|x| match x {
                Access::R(_, o, _) => (false, *o, 0),
                Access::W(_, o, v) => (true, *o, *v),
            })
            .collect::<Vec<_>>()
    };
    let retry = gc_only(b.m.accesses());
    assert_eq!(writes(&retry), writes(&first.all), "the retry writes what a first bring-up writes");
    assert_eq!(shape(&retry), shape(&first.all), "and reads the same registers in the same order");
    assert!(b._carveout.0 == first.bytes, "the carveout, byte for byte, as after a first bring-up");
    assert_eq!((b.c.wait_pos, b.c.ring_pos), (first.b.c.wait_pos, first.b.c.ring_pos));
    let lines = b.e.lines.borrow();
    let retry_lines = &lines[lines_before..];
    assert!(!retry_lines.iter().any(|l| l.1.starts_with("mmu: already enabled")), "{retry_lines:?}");
    assert_eq!(retry_lines.iter().filter(|l| l.1.starts_with("flop reset: PPU job ran")).count(), 1);
    drop(lines);
    let walk = FrontEnd { c: &b.c, states: Default::default() }.run();
    assert!(walk.idle && walk.cl_kicks == 1, "{walk:?}");
}

/// The wait after the job is galcore's idle test for a WAIT/LINK front end:
/// the FE back in the idle loop, and every module but the FE idle. The FE
/// spinning there (IDLE_STATE 0x7ffffffe, what the DK read) and AXI_LP in
/// either state end the wait at its first IDLE_STATE read; the old wait
/// (every module but AXI_LP, FE included) timed out on the same values.
#[test]
fn flop_reset_wait_leaves_out_the_front_end_in_its_idle_loop() {
    assert_eq!(cmdbuf::WAITLINK_IDLE_MASK, 0x7fff_fffe);
    for idle in [FE_IN_WAIT, FE_IN_WAIT | VIVS_HI_IDLE_STATE_AXI_LP, 0x7fff_ffff, 0xffff_ffff] {
        let phys = BASE_STM32MP257F;
        let run = bring_up_idle(phys, true, ON, true, Some(job_done_at(phys)), idle);
        assert_eq!(run.rc, Ok(()), "IDLE_STATE {idle:#x}");
        let idle_reads: Vec<u32> = run
            .ring
            .iter()
            .filter_map(|a| match a {
                Access::R(_, VIVS_HI_IDLE_STATE, v) => Some(*v),
                _ => None,
            })
            .collect();
        assert_eq!(idle_reads, [idle], "one IDLE_STATE read, after the FE reached the idle loop");
        let lines = run.b.e.lines.borrow();
        assert!(!lines.iter().any(|l| l.1.contains("not idle")), "{lines:?}");
        assert!(lines.iter().any(|l| l.1.starts_with("flop reset: PPU job ran")), "{lines:?}");
    }
}

/// The FE back in its idle loop with another module still busy (SH here):
/// the bounded wait, the line naming IDLE_STATE, the stall dump, -ETIMEDOUT.
#[test]
fn flop_reset_with_a_busy_pipe_times_out() {
    let phys = BASE_STM32MP257F;
    let busy = FE_IN_WAIT & !VIVS_HI_IDLE_STATE_SH;
    let run = bring_up_idle(phys, true, ON, true, Some(job_done_at(phys)), busy);
    assert_eq!(run.rc, Err(-ETIMEDOUT));
    let lines = run.b.e.lines.borrow();
    let want = format!("flop reset: pipe: not idle after {} ms (IDLE_STATE 0x7ffffff6)", cmdbuf::FLOP_RESET_TIMEOUT_MS);
    assert!(lines.iter().any(|l| l.1 == want), "{lines:?}");
    assert!(lines.iter().any(|l| l.1.starts_with("ring: ")), "the stall dump");
    assert!(!lines.iter().any(|l| l.1.starts_with("flop reset: PPU job ran")));
}

/* ---- SH_EU module clock gating off (hw::HwOptions::sh_eu_cg_off) ---- */

/// The GC accesses of `init_with` alone on the ST identity or the GC7000UL's.
fn init_log(st: bool, opts: hw::HwOptions) -> Vec<Access> {
    let m = Model::new();
    let e = TestEnv::default();
    if st {
        poke_st_identity(&m);
    } else {
        super::tests::poke_identity(&m);
    }
    m.clear_log();
    hw::init_with(&m, m.base(GC), &e, opts);
    gc_only(m.accesses())
}

fn pmc_writes(log: &[Access]) -> Vec<u32> {
    log.iter()
        .filter_map(|a| match a {
            Access::W(GC, VIVS_PM_MODULE_CONTROLS, v) => Some(*v),
            _ => None,
        })
        .collect()
}

const SH_EU_CG_OFF: hw::HwOptions = hw::HwOptions { sh_eu_cg_off: true, ..OFF };

#[test]
fn sh_eu_cg_off_option_off_writes_the_same_on_both_identities() {
    for st in [true, false] {
        let default = init_log(st, hw::HwOptions::default());
        assert_eq!(default, init_log(st, OFF), "st {st}");
        let w = pmc_writes(&default);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0] & 0x400, 0, "st {st}");
    }
    // and the sequence is the same on both identities
    assert_eq!(init_log(true, OFF), init_log(false, OFF));
}

#[test]
fn sh_eu_cg_off_option_on_adds_bit_10_on_the_st_identity_only() {
    let base = init_log(true, OFF);
    let on = init_log(true, SH_EU_CG_OFF);
    assert_eq!(on.len(), base.len() + 2, "the identity's two reads, nothing else");
    // Remove the two identity reads; the rest differs in bit 10 of 0x104 alone.
    let rest: Vec<Access> =
        on.iter().filter(|a| !matches!(a, Access::R(GC, VIVS_HI_CHIP_MODEL | VIVS_HI_CHIP_REV, _))).cloned().collect();
    assert_eq!(rest.len(), base.len());
    for (a, b) in rest.iter().zip(&base) {
        match (a, b) {
            (Access::W(GC, VIVS_PM_MODULE_CONTROLS, x), Access::W(GC, VIVS_PM_MODULE_CONTROLS, y)) => {
                assert_eq!(*x, *y | 0x400);
            }
            // the read before the write and wr_sync's read-back (which sees the written value)
            (Access::R(GC, VIVS_PM_MODULE_CONTROLS, x), Access::R(GC, VIVS_PM_MODULE_CONTROLS, y)) => {
                assert_eq!(*x & !0x400, *y & !0x400);
            }
            _ => assert_eq!(a, b),
        }
    }
    assert_eq!(pmc_writes(&on), [pmc_writes(&base)[0] | 0x400]);

    let ul_base = init_log(false, OFF);
    let ul_on = init_log(false, SH_EU_CG_OFF);
    assert_eq!(pmc_writes(&ul_on), pmc_writes(&ul_base));
    let ul_rest: Vec<Access> = ul_on
        .iter()
        .filter(|a| !matches!(a, Access::R(GC, VIVS_HI_CHIP_MODEL | VIVS_HI_CHIP_REV, _)))
        .cloned()
        .collect();
    assert_eq!(ul_rest, ul_base);
}

/* ---- the setup of ST's galcore (hw::HwOptions::st_vendor_setup) ---- */

use super::c_golden as golden;
use super::hw::StVendorSetup;

const VENDOR_VALUES: [(u32, StVendorSetup); 3] =
    [(1, StVendorSetup::MmuWords), (2, StVendorSetup::PulseEater), (3, StVendorSetup::Init)];

fn vendor(setup: StVendorSetup) -> hw::HwOptions {
    hw::HwOptions { st_vendor_setup: setup, ..OFF }
}

/// The register writes of the reset, the init and the MMU enable, each in
/// order, the first words of the MMU's setup stream as pairs, and the
/// experiment's console lines.
#[derive(Debug, PartialEq)]
struct Setup {
    reset: Vec<(u32, u32)>,
    init: Vec<(u32, u32)>,
    mmu: Vec<(u32, u32)>,
    stream: Vec<(u32, u32)>,
    lines: Vec<String>,
}

/// A first bring-up and two recoveries over the same registers and carveout,
/// in the shim's order. Before each init the registers it reads hold a worst
/// case: every bit galcore clears set, every bit it sets clear. The model
/// keeps register values over a reset, so the test puts them there; 0x10C
/// stays what the reset wrote.
fn vendor_runs(st: bool, opts: hw::HwOptions) -> Vec<Setup> {
    let m = Model::new();
    if st {
        poke_st_identity(&m);
    } else {
        super::tests::poke_identity(&m);
    }
    let regs = m.base(GC);
    let id = hw::identify(&m, regs, &TestEnv::default()).unwrap();
    let mut mem = vec![0u64; CARVEOUT / 8];
    let take = || {
        let w = writes(&gc_only(m.accesses()));
        m.clear_log();
        w
    };
    let mut runs = Vec::new();
    for _ in 0..3 {
        let e = TestEnv::default();
        m.poke(GC, VIVS_MMUv2_SEC_CONTROL, 0);
        m.clear_log();
        hw::reset_with(&m, regs, &e, &id, opts).unwrap();
        let reset = take();
        for (reg, v) in [(0x100, 0x0014_0020), (0x104, 0), (0x414, 0x0230_0e00), (0x090, 0x0000_0011)] {
            m.poke(GC, reg, v);
        }
        m.clear_log();
        hw::init_with(&m, regs, &e, opts);
        let init = take();
        let mut c = GcCore::new(regs, mem.as_mut_ptr().cast(), BASE_STM32MP257F, CARVEOUT);
        c.id = &id;
        mmu::init(&mut c, &e).unwrap();
        for i in 0..20 {
            c.mem().w32(OFF_MMU_CMD + i * 4, 0);
        }
        mmu::enable_with(&mut c, &m, &e, opts).unwrap();
        assert!(c.mmu_on);
        let word = |i: usize| c.mem().r32(OFF_MMU_CMD + i * 4);
        let stream = (0..10).map(|i| (word(2 * i), word(2 * i + 1))).collect();
        let lines = e.lines.borrow().iter().filter(|l| l.1.contains("vendor-setup")).map(|l| l.1.clone()).collect();
        runs.push(Setup { reset, init, mmu: take(), stream, lines });
    }
    runs
}

/// The C kernel side's recorded writes: what main writes without the option.
fn recorded(t: &[(u8, u32, u32)]) -> Vec<(u32, u32)> {
    t.iter().filter(|a| a.0 == b'W').map(|a| (a.1, a.2)).collect()
}

/// [`recorded`] of the init over [`vendor_runs`]' values, 0x10C with `pe`.
fn recorded_init(pe: u32) -> Vec<(u32, u32)> {
    recorded(golden::HW_INIT)
        .into_iter()
        .map(|(o, v)| match o {
            0x100 => (o, v | 0x0014_0020),
            0x10c => (o, pe),
            _ => (o, v),
        })
        .collect()
}

/// The MMU's setup stream from PTA_CONFIG's word on, and the unused word pair
/// after it.
fn vendor_stream(pta: u32) -> [(u32, u32); 10] {
    [
        (0x0801_006b, pta),
        (0x0801_0e12, 0x0149_0000), // 0x3848
        (0x0801_0e1e, 0x010a_0000), // 0x3878, selects 0 to 3
        (0x0801_0e1e, 0x010a_0001),
        (0x0801_0e1e, 0x010a_0002),
        (0x0801_0e1e, 0x010a_0003),
        (0x0801_0e02, 0x0000_0701), // semaphore FE -> PE
        (0x4800_0000, 0x0000_0701), // stall
        (0x1000_0000, 0),           // END
        (0, 0),
    ]
}

/// The MMU enable's writes with the front end started over `words` 64-bit
/// words in place of the 2 of PTA_CONFIG and END.
fn with_prefetch(mmu: &[(u32, u32)], words: u32) -> Vec<(u32, u32)> {
    let started = |o: u32| o == VIVS_FE_COMMAND_CONTROL || o == VIVS_MMUv2_SEC_COMMAND_CONTROL;
    mmu.iter().map(|&(o, v)| if started(o) { (o, v - 2 + words) } else { (o, v) }).collect()
}

#[test]
fn vendor_setup_off_writes_what_the_driver_always_wrote() {
    assert_eq!(hw::HwOptions::default().st_vendor_setup, StVendorSetup::Off);
    for st in [true, false] {
        for run in vendor_runs(st, OFF) {
            assert_eq!(run.reset, recorded(golden::RESET), "st {st}");
            assert_eq!(run.init, recorded_init(0x015f_0881), "st {st}");
            // the addresses are this carveout's; the rest is the record's
            let want: Vec<(u32, u32)> = recorded(golden::MMU_ENABLE)
                .into_iter()
                .map(
                    |(o, v)| {
                        if v >> 16 == 0x5800 {
                            (o, v - BASE_IMX8MP as u32 + BASE_STM32MP257F as u32)
                        } else {
                            (o, v)
                        }
                    },
                )
                .collect();
            assert_eq!(run.mmu, want, "st {st}");
            assert_eq!(run.stream[..2], [(0x0801_006b, 0), (0x1000_0000, 0)], "st {st}");
            assert!(run.stream[2..].iter().all(|w| *w == (0, 0)), "st {st}");
            assert!(run.lines.is_empty(), "st {st}: {:?}", run.lines);
        }
    }
    // no register is read for it either
    assert_eq!(init_log(true, OFF), init_log(false, OFF));
}

/// Value 1: the stream alone. Value 2: and 0x10C with bit 17 set and bit 18
/// clear. Every other write is the default's.
#[test]
fn vendor_setup_1_and_2_change_the_stream_and_0x10c_alone() {
    let off = vendor_runs(true, OFF);
    for (value, setup, pe) in [(1, StVendorSetup::MmuWords, 0x015f_0881), (2, StVendorSetup::PulseEater, 0x015b_0881)] {
        for (run, off) in vendor_runs(true, vendor(setup)).iter().zip(&off) {
            assert_eq!(run.reset, off.reset, "value {value}");
            assert_eq!(run.init, recorded_init(pe), "value {value}");
            assert_eq!(run.stream, vendor_stream(0), "value {value}");
            assert_eq!(run.mmu, with_prefetch(&off.mmu, 9), "value {value}");
            assert_eq!(run.lines, [format!("hw init: vendor-setup {value} (experiment) 10c=0x{pe:08x}")]);
        }
    }
}

/// Value 3: galcore's writes in galcore's order, 0x008 not among them.
#[test]
fn vendor_setup_3_makes_galcores_reset_and_init() {
    let off = vendor_runs(true, OFF);
    for (run, off) in vendor_runs(true, vendor(StVendorSetup::Init)).iter().zip(&off) {
        // the reset: 0x10C's third write, and 0x3A8 released after it is set
        let mut reset = off.reset.clone();
        let at = |r: &[(u32, u32)], w: (u32, u32)| r.iter().position(|x| *x == w).unwrap() + 1;
        reset.insert(at(&reset, (0x10c, 0x015b_0881)), (0x10c, 0x015b_0880));
        reset.insert(at(&reset, (0x3a8, 1)), (0x3a8, 0));
        assert_eq!(run.reset, reset);
        let init = [
            (0x55c, 0x00ff_ffff),
            (0x414, 0x0200_0e00),
            (0x3a8, 0x0000_0002),
            (0x03c, 0xffff_ffff),
            (0x03c, 0x0000_0000),
            (0x100, 0x0014_0021),
            (0x104, 0x0043_0400),
            (0x10c, 0x015b_0880),
            (0x090, 0x0000_0051),
            (0x014, 0xffff_ffff),
        ];
        assert_eq!(run.init, init);
        assert_eq!(run.stream, vendor_stream(0xfffe_0000));
        assert_eq!(run.mmu, with_prefetch(&off.mmu, 9));
        assert_eq!(run.lines, ["hw init: vendor-setup 3 (experiment) 10c=0x015b0880"]);
    }
}

#[test]
fn vendor_setup_does_nothing_on_another_part() {
    let off = vendor_runs(false, OFF);
    for (value, setup) in VENDOR_VALUES {
        assert_eq!(vendor_runs(false, vendor(setup)), off, "value {value}");
    }
    for (model, revision) in [(0x7000, 0x6203), (0x7000, 0x6204), (0x8000, 0x6204), (0x7000, 0x6205)] {
        let id = GcIdentity { model, revision, ..Default::default() };
        assert_eq!(hw::st_vendor_setup_of(&id, vendor(StVendorSetup::Init)), StVendorSetup::Off);
    }
}

/// The path from C: one `yd_gc_st_vendor_setup` (the board's power-on), then
/// `yd_gc_hw_init` and `yd_gc_mmu_enable` again and again, on a register block
/// in memory. The only test that calls the setter, whose state is global; it
/// keeps to the values that leave 0x100 and 0x104 alone, which
/// tests_clockgate.rs reads through the same entry points.
#[cfg(not(target_arch = "aarch64"))]
#[test]
fn vendor_setup_from_c_holds_for_every_later_init() {
    use crate::env::YdEnv;
    use crate::ffi::{yd_gc_hw_init, yd_gc_mmu_enable, yd_gc_st_vendor_setup};
    use core::ffi::c_void;
    extern "C" fn us(_: *mut c_void, _: u32) {}
    extern "C" fn log(_: *mut c_void, _: u32, _: *const u8, _: usize) {}
    extern "C" fn i2c_w(_: *mut c_void, _: u32, _: *const u8, _: usize) -> i32 {
        -1
    }
    extern "C" fn i2c_wr(_: *mut c_void, _: u32, _: *const u8, _: usize, _: *mut u8, _: usize) -> i32 {
        -1
    }
    extern "C" fn gpio(_: *mut c_void, _: u32, _: u32) -> i32 {
        -1
    }
    let env = YdEnv {
        ctx: core::ptr::null_mut(),
        busy_wait_us: us,
        sleep_ms: us,
        log,
        i2c_write: i2c_w,
        i2c_write_read: i2c_wr,
        gpio_set: gpio,
    };
    let run = || -> (u32, u32) {
        let (mut block, mut mem) = (vec![0u32; 0x1000 / 4], vec![0u64; CARVEOUT / 8]);
        block[VIVS_HI_CHIP_MODEL as usize / 4] = 0x8000;
        block[VIVS_HI_CHIP_REV as usize / 4] = 0x6205;
        block[VIVS_HI_IDLE_STATE as usize / 4] = !0;
        block[VIVS_PM_PULSE_EATER as usize / 4] = 0x015b_0881;
        let id = GcIdentity { model: 0x8000, revision: 0x6205, secure_ahb: true, ..Default::default() };
        let mut c = GcCore::new(block.as_mut_ptr() as usize, mem.as_mut_ptr().cast(), BASE_STM32MP257F, CARVEOUT);
        c.id = &id;
        // SAFETY: `regs` is the block above, which outlives the call; `env` is valid.
        assert_eq!(unsafe { yd_gc_hw_init(&mut c, &env) }, 0);
        mmu::init(&mut c, &env).unwrap();
        // SAFETY: as above; `c` has its carveout and its identity.
        assert_eq!(unsafe { yd_gc_mmu_enable(&mut c, &env) }, 0);
        // SAFETY: inside the block the calls wrote through its address.
        let pe = unsafe { core::ptr::read_volatile((c.regs + VIVS_PM_PULSE_EATER as usize) as *const u32) };
        (pe, c.mem().r32(OFF_MMU_CMD + 8))
    };
    const END: u32 = 0x1000_0000;
    const STATE_3848: u32 = 0x0801_0e12;
    assert_eq!(run(), (0x015f_0881, END), "off until a board calls");
    for (value, want) in [
        (1, (0x015f_0881, STATE_3848)),
        (2, (0x015b_0881, STATE_3848)),
        (4, (0x015f_0881, END)),
        (0, (0x015f_0881, END)),
    ] {
        yd_gc_st_vendor_setup(value);
        for init in 0..3 {
            assert_eq!(run(), want, "value {value} init {init}");
        }
    }
    for (value, setup) in VENDOR_VALUES {
        assert_eq!(StVendorSetup::from_c(value), setup);
        assert_eq!(setup as u32, value);
    }
}
