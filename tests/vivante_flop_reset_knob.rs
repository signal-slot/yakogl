// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The lane-z knob's mode 7 (src/core/gpu/vivante/knobs_lane_z.rs,
//! `LANE_Z_FLOP_RESET`, the test knob `gc_debug_set_lane_z_literals(7)`):
//! plan #548's flop-reset-knob (issue #29705,
//! docs/notes/stm32mp257f-dk-lane-z.md sections 5 and 6.1). On the ST row
//! every frame's stream opens with galcore's PPU flop-reset job
//! (src/core/gpu/vivante/flop_reset.rs, pinned in
//! tests/vivante_flop_reset_job.rs) before the context init; its three
//! buffers come from the frame arena. A diagnostic A/B mode. The DK has run
//! it (slices tools/cts/log/2026-12-23-mp2-gltest-820b658f-lanezab and
//! tools/cts/log/2026-12-23-mp2-gles2-27e77735-rerun-mode7); the flop reset
//! it applies was confirmed on the DK, and the ring init now runs that job by
//! default (docs/notes/stm32mp257f-dk-lane-z.md, section 6.14).
//!
//! Pinned here, through the two functions `frame_open` calls
//! (`backend::flop_reset_prelude` with an arena of this test's, then
//! `backend::emit_frame_start`):
//!
//! - mode 7 is the only mode that runs the job, only on the ST row, and it
//!   compiles as mode 0 (no dual16 bits, no Mesa `PS_MSAA_CONFIG` word);
//! - the ST build under mode 7: the stream opens with the builder's command
//!   words for the buffers the arena handed out (galcore's encoding), then
//!   mode 0's context-init words byte for byte; the input buffer holds the
//!   input image and the shader buffer the builder's four instructions; the
//!   first `GL_API_MODE` after the job is OPENGL;
//! - an arena with no room under mode 7 on the ST build fails the open;
//! - modes 0-4 and unknown values open with mode 0's words and take nothing
//!   from the arena; modes 5 and 6 open with their own context init (no job);
//! - the GC7000 test-knobs build under mode 7 opens with mode 0's words;
//! - the C setter accepts 7 and returns the previous mode (`test-knobs`).
//!
//!   cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online,test-knobs --test vivante_flop_reset_knob
//!   cargo test --no-default-features --features host-test,vivante-st,shaderc-online --test vivante_flop_reset_knob
//!
//! gate: test host-test,gpu-vivante,shaderc-online,test-knobs every-declared
//! gate: test host-test,vivante-st,shaderc-online

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::vivante::backend::{emit_context_init, emit_frame_start, flop_reset_prelude};
use yakogl::vivante::cmd::GcCmd;
use yakogl::vivante::knobs_lane_z::{
    dual16_sh_config_for, f20_literals_for, flop_reset, flop_reset_for, fs_zw_split_for, mode, ps_msaa_config_init_for,
    s20_literals_for, set_mode, LANE_Z_DUAL16_SH_CONFIG, LANE_Z_FLOP_RESET, LANE_Z_FS_ZW_SPLIT,
    LANE_Z_LITERALS_CONSTANT_FILE, LANE_Z_LITERALS_CONSTANT_FILE_INT, LANE_Z_LITERALS_IMMEDIATE,
    LANE_Z_LITERALS_PROFILE, LANE_Z_PS_MSAA_CONFIG_INIT,
};
use yakogl::vivante::profile::{self, GCNANOULTRA31_VIP2_ST, PROFILES};
use yakogl::vivante::regs::*;
use yakogl_core::gpu::vivante::flop_reset::{
    flop_reset_job, FlopResetBuffers, BUFFER_ALIGN, INPUT_BYTES, INPUT_IMAGE, OUTPUT_BYTES, PPU_ENCODING_GALCORE,
    SHADER_BYTES,
};

/// Every mode but 5, 6 and 7 whose frame opens with mode 0's words, the
/// unknown values included.
const PLAIN_MODES: [i32; 8] = [
    LANE_Z_LITERALS_PROFILE,
    LANE_Z_LITERALS_IMMEDIATE,
    LANE_Z_LITERALS_CONSTANT_FILE,
    LANE_Z_LITERALS_CONSTANT_FILE_INT,
    LANE_Z_FS_ZW_SPLIT,
    100,
    -1,
    i32::MAX,
];

/// The built row is the ST one (`vivante-st`).
const ST_BUILD: bool = cfg!(feature = "vivante-st");

/// Puts the thread's knob back to what it was, even when a test panics.
struct Knob(i32);
impl Knob {
    fn set(m: i32) -> Knob {
        Knob(set_mode(m))
    }
}
impl Drop for Knob {
    fn drop(&mut self) {
        set_mode(self.0);
    }
}

/// A frame arena of this test's: `arena_alloc`'s bump rule over a host
/// buffer, at a made-up GPU base.
struct Arena {
    mem: Vec<u32>,
    used: usize,
    gpu: u64,
    /// The (offset, bytes) of each allocation, in order.
    taken: Vec<(usize, usize)>,
}

impl Arena {
    fn new(bytes: usize) -> Arena {
        Arena { mem: vec![0xdead_beef; bytes / 4], used: 0, gpu: 0x4010_0000, taken: Vec::new() }
    }
    fn alloc(&mut self, bytes: usize, align: usize) -> Option<(*mut u8, u64)> {
        let off = (self.used + (align - 1)) & !(align - 1);
        if off + bytes > self.mem.len() * 4 {
            return None;
        }
        self.used = off + bytes;
        self.taken.push((off, bytes));
        // SAFETY: `off + bytes` is inside `mem` (checked).
        Some((unsafe { (self.mem.as_mut_ptr() as *mut u8).add(off) }, self.gpu + off as u64))
    }
    fn words(&self, off: usize, bytes: usize) -> &[u32] {
        &self.mem[off / 4..(off + bytes) / 4]
    }
}

/// What `frame_open` writes under `m`, and the arena it took from.
fn open_words(m: i32, arena_bytes: usize) -> (Result<Vec<u32>, ()>, Arena) {
    let _k = Knob::set(m);
    let mut arena = Arena::new(arena_bytes);
    let prelude = match flop_reset_prelude(|b, a| arena.alloc(b, a)) {
        Ok(p) => p,
        Err(()) => return (Err(()), arena),
    };
    let mut buf = vec![0u32; 2048];
    let mut c = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: buf.len() as u32, overflow: false };
    emit_frame_start(&mut c, prelude.as_ref().map(|p| &p[..]));
    assert!(!c.overflow);
    buf.truncate(c.used as usize);
    (Ok(buf), arena)
}

/// The context init's words under `m`, alone.
fn init_words(m: i32) -> Vec<u32> {
    let _k = Knob::set(m);
    let mut buf = vec![0u32; 1024];
    let mut c = GcCmd { words: buf.as_mut_ptr(), used: 0, cap: buf.len() as u32, overflow: false };
    emit_context_init(&mut c);
    assert!(!c.overflow);
    buf.truncate(c.used as usize);
    buf
}

/// (register, value) pairs of the LOAD_STATE commands, in
/// stream order.
fn load_states(words: &[u32]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < words.len() {
        let w = words[i];
        if w & 0xf800_0000 == GC_OP_LOAD_STATE {
            let count = ((w >> 16) & 0x3ff) as usize;
            let base = (w & 0xffff) * 4;
            for k in 0..count {
                out.push((base + 4 * k as u32, words[i + 1 + k]));
            }
            i += 1 + count;
            i += i & 1; /* the pad word of an even count */
        } else {
            i += 1;
        }
    }
    out
}

#[test]
fn mode_7_is_the_st_rows_flop_reset_only() {
    assert_eq!(LANE_Z_FLOP_RESET, 7);
    let mut st_rows = 0;
    for p in PROFILES {
        let st = p.model == GCNANOULTRA31_VIP2_ST.model
            && p.revision == GCNANOULTRA31_VIP2_ST.revision
            && p.product == GCNANOULTRA31_VIP2_ST.product
            && p.customer == GCNANOULTRA31_VIP2_ST.customer;
        st_rows += st as usize;
        assert_eq!(flop_reset_for(p, LANE_Z_FLOP_RESET), st, "{:?}", p.name);
        for m in PLAIN_MODES.into_iter().chain([LANE_Z_DUAL16_SH_CONFIG, LANE_Z_PS_MSAA_CONFIG_INIT]) {
            assert!(!flop_reset_for(p, m), "{:?} mode {m}", p.name);
        }
        /* mode 7 is not mode 5 */
        assert!(!dual16_sh_config_for(p, LANE_Z_FLOP_RESET), "{:?}", p.name);
    }
    assert!(st_rows >= 1);
    assert!(flop_reset_for(&GCNANOULTRA31_VIP2_ST, LANE_Z_FLOP_RESET));
    assert!(!ps_msaa_config_init_for(LANE_Z_FLOP_RESET));
}

#[test]
fn mode_7_compiles_as_mode_0() {
    let m = LANE_Z_FLOP_RESET;
    assert_eq!(f20_literals_for(m), f20_literals_for(LANE_Z_LITERALS_PROFILE));
    assert_eq!(s20_literals_for(m), s20_literals_for(LANE_Z_LITERALS_PROFILE));
    assert_eq!(fs_zw_split_for(m), fs_zw_split_for(LANE_Z_LITERALS_PROFILE));
}

#[test]
fn the_frame_opens_as_the_mode_says() {
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert!(!flop_reset());
    assert_eq!(ST_BUILD, *profile::ACTIVE == GCNANOULTRA31_VIP2_ST);

    /* mode 0: the context init alone, nothing taken from the arena */
    let (base, arena) = open_words(LANE_Z_LITERALS_PROFILE, 4096);
    let base = base.unwrap();
    assert_eq!(base, init_words(LANE_Z_LITERALS_PROFILE));
    assert!(arena.taken.is_empty());

    /* modes 0-4 and unknown values: mode 0's words, byte for byte */
    for m in PLAIN_MODES {
        let (w, arena) = open_words(m, 4096);
        assert_eq!(w.unwrap(), base, "mode {m}");
        assert!(arena.taken.is_empty(), "mode {m}");
    }

    /* modes 5 and 6: their own context init, no job */
    for m in [LANE_Z_DUAL16_SH_CONFIG, LANE_Z_PS_MSAA_CONFIG_INIT] {
        let (w, arena) = open_words(m, 4096);
        assert_eq!(w.unwrap(), init_words(m), "mode {m}");
        assert!(arena.taken.is_empty(), "mode {m}");
    }

    /* mode 7 */
    {
        let _k = Knob::set(LANE_Z_FLOP_RESET);
        assert_eq!(flop_reset(), ST_BUILD);
    }
    let (m7, arena) = open_words(LANE_Z_FLOP_RESET, 4096);
    let m7 = m7.unwrap();
    if !ST_BUILD {
        /* the GC7000 (and every other row): mode 0's bytes */
        assert_eq!(m7, base);
        assert!(arena.taken.is_empty());
        return;
    }

    /* the ST row: the job for the buffers the arena handed out, then mode
     * 0's words */
    assert_eq!(arena.taken.len(), 3);
    let [(i_off, i_bytes), (o_off, o_bytes), (s_off, s_bytes)] = arena.taken[..] else { unreachable!() };
    assert_eq!((i_bytes, o_bytes, s_bytes), (INPUT_BYTES, OUTPUT_BYTES, SHADER_BYTES));
    for off in [i_off, o_off, s_off] {
        assert_eq!(off % BUFFER_ALIGN, 0);
    }
    assert!(i_off + i_bytes <= o_off && o_off + o_bytes <= s_off, "three disjoint buffers");
    assert!(arena.used <= 1024, "about 1 KiB of the arena");
    let gpu = |off: usize| (arena.gpu + off as u64) as u32;
    let job = flop_reset_job(
        FlopResetBuffers { input: gpu(i_off), output: gpu(o_off), shader: gpu(s_off) },
        PPU_ENCODING_GALCORE,
    );
    let n = job.commands.len();
    assert_eq!(m7.len(), n + base.len());
    assert_eq!(m7[..n], job.commands[..], "the stream opens with the job");
    assert_eq!(m7[n..], base[..], "then mode 0's words, byte for byte");

    /* the buffers' contents */
    assert_eq!(arena.words(i_off, i_bytes), &INPUT_IMAGE[..]);
    assert_eq!(arena.words(s_off, s_bytes), &job.instructions[..]);
    assert!(arena.words(o_off, o_bytes).iter().all(|&w| w == 0xdead_beef), "the output is left unwritten");

    /* the job leaves OpenCL mode; the first GL_API_MODE after it is OPENGL */
    let after = load_states(&m7[n..]);
    let api = after.iter().find(|s| s.0 == GC_GL_API_MODE).unwrap();
    assert_eq!(api.1, GC_API_MODE_OPENGL);
    let pipe = after.iter().position(|s| s.0 == GC_GL_PIPE_SELECT).unwrap();
    assert_eq!(pipe, 0, "the context init selects the 3D pipe first");
}

#[test]
fn an_arena_without_room_fails_the_open_under_mode_7() {
    let (w, _) = open_words(LANE_Z_FLOP_RESET, INPUT_BYTES + OUTPUT_BYTES);
    if ST_BUILD {
        assert!(w.is_err());
    } else {
        assert!(w.is_ok());
    }
    /* mode 0 takes nothing, so no arena is too small */
    assert!(open_words(LANE_Z_LITERALS_PROFILE, 0).0.is_ok());
}

/// The C setter takes mode 7 like any other and hands the previous mode
/// back; what the frame's open does under it is the test above.
#[cfg(feature = "test-knobs")]
#[test]
fn the_c_setter_accepts_mode_7() {
    use yakogl::vivante::knobs_lane_z::gc_debug_set_lane_z_literals;
    assert_eq!(mode(), LANE_Z_LITERALS_PROFILE);
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_FLOP_RESET), LANE_Z_LITERALS_PROFILE);
    assert_eq!(mode(), LANE_Z_FLOP_RESET);
    assert_eq!(flop_reset(), ST_BUILD);
    assert_eq!(gc_debug_set_lane_z_literals(LANE_Z_LITERALS_PROFILE), LANE_Z_FLOP_RESET);
    assert!(!flop_reset());
}
