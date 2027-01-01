// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Draws of several colour targets on the GC7000UL, on the rig of
//! `backend_tests.rs`: dEQP-GLES3 `fragment_out.array.float.{rgba16f,rg16f}_*`
//! (causes `gc-16f-target` and `gc-16f-attach-n`) and `fragment_out.random.*`
//! with the 64-bit integer array cases (issue #24,
//! docs/notes/gc-int64-mixed-targets.md).
//!
//! The pixel engine writes 64-bit pixels into a LINEAR surface at the wrong
//! places (gl_test case 44), and PE_LOGIC_OP SINGLE_BUFFER is one switch for
//! every target of a draw (the 8-RT bank's RT_CONFIG has no tiled bit). The
//! GL core hands every colour texture level and renderbuffer over as an
//! owned TILED level (`GlesDraw::target_tiled`, docs/notes/gc-tiled-storage.md),
//! so such a draw renders every target in place (`backend::owned_mrt`): RT0
//! through PE_PIPE_COLOR_ADDR and PE_COLOR_STRIDE, RT1.. through the 8-RT
//! bank's address and RT_CONFIG stride, each stride a row of the 16-padded
//! width in the target's own pixels, SINGLE_BUFFER 2, or 3 when a target is
//! 16 bits or narrower (Mesa's value). A draw with a target of 64 bits or
//! more in linear storage, or with a linear target beside an owned one, is
//! refused by name. These tests build the draw without the GL core and mark
//! its targets owned themselves; tests/gc_tiled_storage_mrt.rs draws the
//! same shapes through GL and reads the storage back.

use super::*;

/// The family's draw: RG32I, R8I and RGB8 (stored as XRGB8888).
const MIXED: [u8; 3] = [GLES_SURF_RG32I, GLES_SURF_R8I, GLES_SURF_XRGB8888];

fn bpp_of(format: u8) -> usize {
    gles_surf_bytes_per_pixel(format) as usize
}

/// An 8x8 level a format of `formats`, each in storage of its own with the
/// owned layout's 16x8 padded size, and a draw of one fragment output a
/// target into them (output k to target k, as dEQP's array draws). Bit `k`
/// of `owned` marks target `k` an owned level (`GlesDraw::target_tiled`).
fn mrt(rig: &Rig, formats: &[u8], owned: u8) -> (Vec<OsalGpuMem>, GlesDraw, Box<ShcShader>) {
    let n = formats.len();
    let mut mems = Vec::new();
    for &f in formats {
        let mut mem = OsalGpuMem::ZERO;
        assert_eq!(osal::gpu_alloc(GC_HEAP_DATA, 16 * 8 * bpp_of(f), OSAL_MEM_DATA, &mut mem), 0);
        assert!(!mem.cpu.is_null());
        mems.push(mem);
    }
    let mut fs = Box::new(*rig.fs);
    fs.viv.ps_color_out_reg = 3;
    fs.viv.num_out = n as u8;
    for k in 0..n {
        fs.viv.out[k] = ShcVivIo { reg: 3 + k as u8, slot: 4 + k as u8, components: 4, interp: 0, name: [0; 32] };
    }
    let mut d = rig.draw(3);
    (d.target_gpu, d.target_cpu, d.target_w, d.target_h) = (mems[0].gpu, mems[0].cpu, 8, 8);
    d.target_format = formats[0];
    d.target_tiled = owned;
    d.viewport = [0, 0, 8, 8];
    (d.ds_w, d.ds_h) = (8, 8);
    d.num_targets = n as u8;
    for (k, m) in mems.iter().enumerate() {
        d.targets[k] = GlesDrawTarget { gpu: m.gpu, w: 8, h: 8, format: formats[k], out_shift: 0 };
    }
    d.fs = &*fs;
    (mems, d, fs)
}

fn free(mems: &mut [OsalGpuMem]) {
    for m in mems {
        osal::gpu_free(m);
    }
}

/// The SINGLE_BUFFER field of PE_LOGIC_OP.
fn single_buffer_of(s: &Stream) -> u32 {
    (s.reg(GC_PE_LOGIC_OP) >> 8) & 3
}

/// Hardware target `rt`'s address and stride in the stream, and its PE
/// format: RT0 in PE_PIPE_COLOR_ADDR, PE_COLOR_STRIDE and PE_COLOR_FORMAT's
/// extended format, the others in the 8-RT bank.
fn target_words(s: &Stream, rt: usize) -> (u64, u32, u32) {
    if rt == 0 {
        assert_eq!(s.reg(pe_pipe_color_addr(1)), s.reg(pe_pipe_color_addr(0)));
        let f = s.reg(GC_PE_COLOR_FORMAT);
        let fmt = if f & GC_PE_COLOR_FORMAT_FORMAT_MASK != 0 { (f >> 24) & 0x7f } else { f & 0xf };
        (u64::from(s.reg(pe_pipe_color_addr(0))), s.reg(GC_PE_COLOR_STRIDE), fmt)
    } else {
        let cfg = s.reg(pe_rt_config_8(rt as u32));
        assert_eq!(cfg, rt_config_stride(cfg & 0xffff) | rt_config_format((cfg >> 20) & 0x3f), "no other bit");
        (u64::from(s.reg(pe_rt_addr_8_pipe(rt as u32, 0))), cfg & 0xffff, (cfg >> 20) & 0x3f)
    }
}

/// Every target of `formats` is drawn in place: its own storage, a row of
/// the 16-padded width in its own pixels, its own PE format, TILED (no
/// SUPER_TILED bit), under SINGLE_BUFFER `single`.
fn assert_in_place(s: &Stream, mems: &[OsalGpuMem], formats: &[u8], single: u32) {
    assert_eq!(single_buffer_of(s), single, "{formats:?}");
    let f = s.reg(GC_PE_COLOR_FORMAT);
    assert_eq!(f & (GC_PE_COLOR_FORMAT_SUPER_TILED | GC_PE_COLOR_FORMAT_SUPER_TILED_NEW), 0, "TILED, not supertiled");
    for (rt, &format) in formats.iter().enumerate() {
        let (addr, stride, fmt) = target_words(s, rt);
        assert_eq!(addr, mems[rt].gpu, "{formats:?} RT{rt}: the owned level itself");
        assert_eq!(stride, 16 * bpp_of(format) as u32, "{formats:?} RT{rt}: the padded row in its own pixels");
        assert_eq!(fmt, pe_color_format(format).0, "{formats:?} RT{rt}: its own PE format");
    }
}

/// dEQP's `fragment_out.array.float.rgba16f_*` draw: three RGBA16F targets,
/// each an owned level drawn TILED in place, and the 64-bit integer arrays
/// the same way.
#[test]
fn three_owned_64_bit_targets_are_drawn_in_place() {
    for format in [GLES_SURF_RGBA16F, GLES_SURF_RGBA16I, GLES_SURF_RGBA16UI, GLES_SURF_RG32I, GLES_SURF_RG32UI] {
        let rig = Rig::new();
        let formats = [format; 3];
        let (mut mems, d, _fs) = mrt(&rig, &formats, 0x7);
        let s = rig.submit(&d);
        assert_in_place(&s, &mems, &formats, 2);
        assert_eq!(gc_finish(), 0);
        free(&mut mems);
    }
}

/// `fragment_out.random.*`'s draw, RG32I + R8I + RGB8, is accepted in every
/// order of its three targets, each in place in its own pixel size, under
/// SINGLE_BUFFER 3 (R8I is 16 bits or narrower).
#[test]
fn rg32i_beside_r8i_and_rgb8_is_drawn_in_place_in_each_pixel_size() {
    for order in [[0usize, 1, 2], [1, 0, 2], [2, 1, 0]] {
        let rig = Rig::new();
        let formats = order.map(|i| MIXED[i]);
        let (mut mems, d, _fs) = mrt(&rig, &formats, 0x7);
        // SAFETY: `d` is a live draw for the length of the call.
        assert_eq!(unsafe { gc_draw(&d) }, 0, "accepted, not -ENOTSUP: {order:?}");
        assert_eq!(gc_flush(), 0);
        assert_in_place(&rig.last_stream(), &mems, &formats, 3);
        assert_eq!(gc_finish(), 0);
        free(&mut mems);
    }
}

/// Without a 16-bit-or-narrower target the draw keeps SINGLE_BUFFER 2, as
/// the all-64-bit draws do: RGBA16UI beside RGBA8, and RGBA16F beside RGBA8.
#[test]
fn a_64_bit_target_beside_32_bit_ones_keeps_single_buffer_2() {
    for formats in [[GLES_SURF_RGBA16UI, GLES_SURF_RGBA8888], [GLES_SURF_RGBA8888, GLES_SURF_RGBA16F]] {
        let rig = Rig::new();
        let (mut mems, d, _fs) = mrt(&rig, &formats, 0x3);
        let s = rig.submit(&d);
        assert_in_place(&s, &mems, &formats, 2);
        assert_eq!(gc_finish(), 0);
        free(&mut mems);
    }
}

/// What cannot render every target tiled in place is refused by name: a
/// 64-bit target in linear storage (alone or among others), a linear target
/// beside an owned one, and one storage in two slots. Targets of 32 bits or
/// fewer that are all linear are still drawn linear.
#[test]
fn a_draw_with_a_64_bit_or_mixed_linear_target_is_refused() {
    let rig = Rig::new();
    for (formats, owned, what) in [
        (&[GLES_SURF_RGBA16F; 3][..], 0u8, "three RGBA16F targets in linear storage"),
        (&MIXED[..], 0, "RG32I in linear storage beside narrower ones"),
        (&MIXED[..], 0x1, "linear R8I and RGB8 beside an owned RG32I"),
        (&MIXED[..], 0x6, "a linear RG32I beside owned targets"),
        (&[GLES_SURF_RGBA8888; 2][..], 0x2, "a linear RGBA8 beside an owned one"),
    ] {
        let (mut mems, d, _fs) = mrt(&rig, formats, owned);
        assert_eq!(owned_mrt(&d), None, "{what}");
        // SAFETY: `d` is a live draw for the length of the call.
        assert_eq!(unsafe { gc_draw(&d) }, -crate::util::ENOTSUP, "{what}");
        free(&mut mems);
    }

    let (mut mems, mut d, _fs) = mrt(&rig, &[GLES_SURF_RG32I, GLES_SURF_RG32I, GLES_SURF_XRGB8888], 0x7);
    d.targets[1].gpu = mems[0].gpu;
    // SAFETY: as above.
    assert_eq!(unsafe { gc_draw(&d) }, -crate::util::ENOTSUP, "one storage in two slots");
    free(&mut mems);

    let formats = [GLES_SURF_RGBA8888; 2];
    let (mut mems, d, _fs) = mrt(&rig, &formats, 0);
    let s = rig.submit(&d);
    assert_eq!(single_buffer_of(&s), 1, "two linear RGBA8 targets: linear");
    assert_eq!(target_words(&s, 0).0, mems[0].gpu);
    assert_eq!(target_words(&s, 1).0, mems[1].gpu);
    assert_eq!(gc_finish(), 0);
    free(&mut mems);
}

/// The short answers of a draw with one target (`backend::one_target`) are
/// the full walk's, over target counts, every surface format in slot 0, the
/// later slots bound or not (128-bit among them) and owned levels.
#[test]
fn one_target_short_answers_equal_the_full_walk() {
    let rig = Rig::new();
    let base = rig.draw(3);
    let later = [GLES_SURF_RGBA8888, GLES_SURF_RGBA16F, GLES_SURF_RGBA32I, GLES_SURF_RGBA32UI];
    let (mut short, mut long, mut owned) = (false, false, false);
    for num_targets in 0..=5u8 {
        for format in GLES_SURF_RGBA8888..=GLES_SURF_R11F_G11F_B10F {
            for (bound, tiled) in [(false, 0), (false, 0xf), (true, 0), (true, 0x1), (true, 0x2), (true, 0xf)] {
                for (target_gpu, other) in [0, base.target_gpu].into_iter().flat_map(|g| later.map(|f| (g, f))) {
                    let mut d = base;
                    (d.num_targets, d.target_format, d.target_gpu, d.target_tiled) =
                        (num_targets, format, target_gpu, tiled);
                    d.targets[0] = GlesDrawTarget { gpu: target_gpu, w: 64, h: 64, format, out_shift: 0 };
                    for k in 1..4 {
                        let gpu = if bound { base.target_gpu + 0x10_0000 * k as u64 } else { 0 };
                        d.targets[k] = GlesDrawTarget { gpu, w: 64, h: 64, format: other, out_shift: 0 };
                    }
                    let what = (num_targets, format, target_gpu, other, bound, tiled);
                    let full = walk_target_list(&d);
                    assert_eq!(hw_target_list(&d), full, "{what:?}");
                    assert_eq!(owned_mrt(&d), walk_owned_mrt(&d), "{what:?}");
                    if one_target(&d) {
                        short = true;
                        assert_eq!(full.n, 1, "{what:?}");
                        assert_eq!(walk_owned_mrt(&d), None, "{what:?}");
                    } else {
                        long |= full.n > 1;
                        owned |= owned_mrt(&d).is_some();
                    }
                }
            }
        }
    }
    assert!(short && long && owned, "{short} {long} {owned}");
}
