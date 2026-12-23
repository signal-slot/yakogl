// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! gl_test cases 106 mrt3 and 245 mrt4's draw-buffer lists with a GL_NONE
//! between two colour targets: glDrawBuffers({ATT0, GL_NONE, ATT2}) and
//! ({GL_NONE, ATT1, GL_NONE, ATT3}). The GL core hands such a list as its
//! targets in draw-buffer order after the leading GL_NONE ones
//! (`targets[0].out_shift`), a GL_NONE between two of them kept as a target
//! with `gpu` 0 (gl/draw.rs `resolve_targets`). The back end makes each
//! GL_NONE before the last target an empty render-target slot of the frame
//! ([`TargetKey::empty`], `frame::OpenFrame::empty_slots`), the targets
//! with memory taking the other slots in order, so fragment output s goes
//! to slot s, draw buffer s, and an empty slot's output goes nowhere. Mesa
//! panfrost does the same with a NULL colour buffer in the middle of
//! `fb->cbufs`: a dummy render target that stores nothing (`pan_emit_rt`
//! for `!rt`, pan_desc.c:984-1001, 1323-1340), a disabled blend
//! descriptor (pan_cmdstream.c:298-307), out of the render target mask
//! (`fb_rt_mask`, pan_context.c:457-462), and each blend descriptor's
//! `RT` its own slot.
//!
//! The back end half: the slot mask and the frame's targets a draw of each
//! list opens, the colour preload program it picks, and the clear of one
//! draw buffer (glClearBuffer names draw buffer k; the frame counts only
//! the targets with memory). The frame half, the descriptors of that mask:
//! the framebuffer's render targets, the draw's blend descriptors and
//! render target mask, and the colour preload's descriptors.
//!
//! Gate: the mali lib row of src/mali/check.rows (this crate's --lib tests).

use super::tests::{target, triangle, with_programs, Rig, TRI_FS, TRI_VS, VERTICES};
use super::*;
use crate::mali::frame::Target;
use crate::mali::frame_drawbuf0_tests::{attachment, build, internal, is_off, Built};
use crate::mali::genxml::v10::{
    Blend, BlendMode, DcdFlags1, Draw, FramebufferParameters, PrePostFrameShaderMode, RtClear,
};

/// The GL core's draw of a list: `slots[s]` is draw buffer s, `Some(a)`
/// writing attachment a of 64x64 RGBA8 at `t + a * 0x4000` (as
/// [`attachment`] lays them out), `None` GL_NONE.
fn listed(t: u64, slots: &[Option<u64>]) -> GlesDraw {
    let mut d = triangle(t, &VERTICES);
    let lead = slots.iter().take_while(|s| s.is_none()).count();
    let at = |a: u64| backend::GlesDrawTarget {
        gpu: t + a * 0x4000,
        w: 64,
        h: 64,
        format: backend::GLES_SURF_RGBA8888,
        out_shift: 0,
    };
    let last = slots.iter().rposition(Option::is_some).expect("a target");
    for (k, s) in slots[lead..=last].iter().enumerate() {
        d.targets[k] = s.map_or(backend::GlesDrawTarget::ZERO, at);
    }
    d.targets[0].out_shift = lead as u8;
    d.target_gpu = d.targets[0].gpu;
    d.num_targets = (last - lead + 1) as u8;
    d
}

/// {ATT0, GL_NONE, ATT2} and {GL_NONE, ATT1, GL_NONE, ATT3}.
const MRT3: [Option<u64>; 3] = [Some(0), None, Some(2)];
const MRT4: [Option<u64>; 4] = [None, Some(1), None, Some(3)];

fn key(d: &GlesDraw) -> TargetKey {
    TargetKey::of(d, 256, frame::TargetFormat::Rgba8888)
}

/// The key of each list: its GL_NONE slots empty, the targets with memory
/// in order, the preload program the one of the other slots.
#[test]
fn a_gl_none_between_targets_is_an_empty_slot() {
    let t = 0x40_0000_0000;
    let k3 = key(&listed(t, &MRT3));
    assert_eq!(empty_slots(&k3), 0b010, "{{ATT0, NONE, ATT2}}: slot 1 empty");
    assert_eq!(k3.gpu, t);
    let more: Vec<u64> = k3.more.iter().flatten().map(|m| m.gpu).collect();
    assert_eq!(more, [t + 2 * 0x4000], "target 1 is attachment 2");
    assert_eq!(every_slot(&k3, 1), 0b101);

    let k4 = key(&listed(t, &MRT4));
    assert_eq!(empty_slots(&k4), 0b0101, "{{NONE, ATT1, NONE, ATT3}}: slots 0 and 2 empty");
    assert_eq!(k4.gpu, t + 0x4000);
    let more: Vec<u64> = k4.more.iter().flatten().map(|m| m.gpu).collect();
    assert_eq!(more, [t + 3 * 0x4000], "target 1 is attachment 3");
    assert_eq!(every_slot(&k4, 1), 0b1010);

    /* a list with no GL_NONE in it, and one with a leading one alone, are
     * as before */
    assert_eq!(empty_slots(&key(&listed(t, &[Some(0), Some(1), Some(2)]))), 0);
    assert_eq!(empty_slots(&key(&listed(t, &[None, Some(1)]))), 0b1);
    /* the same targets at other slots are another frame */
    assert_ne!(k3, key(&listed(t, &[Some(0), Some(2)])));
    /* a trailing GL_NONE (the GL core ends the list before it) is no slot */
    let mut trailing = listed(t, &[Some(0), Some(1)]);
    trailing.num_targets = 3;
    assert_eq!(empty_slots(&key(&trailing)), 0);
}

/// glClearBuffer(GL_COLOR, n) names draw buffer n (after the leading
/// GL_NONE ones); the frame's target k is the k-th with memory.
#[test]
fn a_clear_of_one_draw_buffer_reaches_its_target() {
    let t = 0x40_0000_0000;
    let d3 = listed(t, &MRT3);
    assert_eq!(dense_clear_mask(&d3, 0b001), 0b01);
    assert_eq!(dense_clear_mask(&d3, 0b100), 0b10, "draw buffer 2 is target 1");
    assert_eq!(dense_clear_mask(&d3, 0b010), 0, "the GL_NONE draw buffer clears nothing");
    let d4 = listed(t, &MRT4);
    /* the GL core's mask is past the leading GL_NONE: bit 2 draw buffer 3 */
    assert_eq!(dense_clear_mask(&d4, 0b100), 0b10, "draw buffer 3 is target 1");
    assert_eq!(dense_clear_mask(&d4, 0x80), 0, "a mask of dropped draw buffers clears nothing");
}

/// The open frame of each list's draw through the back end: its targets,
/// its empty slots, and a glClearBuffer of the draw buffer after the
/// GL_NONE.
#[test]
fn the_back_end_opens_the_frame_of_each_list() {
    let _rig = Rig::new(true);
    assert_eq!(mali_init(), 0);
    let t = target();
    with_programs(TRI_VS, TRI_FS, |vs, fs| {
        for (slots, empty) in [(&MRT3[..], 0b010), (&MRT4[..], 0b0101)] {
            let mut d = listed(t, slots);
            (d.vs, d.fs) = (vs, fs);
            let _ = mali_finish();
            // SAFETY: the rig serialises the backend; one short-lived reference.
            let g = unsafe { STATE.get() };
            g.open = None;
            assert_eq!(record_in(g, &d), Ok(()), "{slots:?}");
            let o = g.open.as_ref().expect("an open frame");
            assert_eq!(o.frame.empty_slots, empty, "{slots:?}");
            assert_eq!((o.frame.target_count(), o.frame.slot_count()), (2, slots.len() as u32));
            assert_eq!(o.target.gpu, d.target_gpu);
            assert_eq!(o.frame.more_targets[0].map(|m| m.gpu), Some(d.targets[2].gpu));
            assert!(o.frame.more_targets[1].is_none());
            assert_eq!(o.frame.draws, 1);

            /* a frame that starts with glClearBuffer of the last draw
             * buffer: target 1 starts from the clear colour, target 0 from
             * its old image, drawn back into its slot */
            let mut clear = d;
            (clear.index_count, clear.clear_target_mask, clear.clear_rgba) = (0, 0b100, [1.0, 0.0, 0.0, 1.0]);
            let _ = mali_finish();
            let g = unsafe { STATE.get() };
            g.open = None;
            assert_eq!(record_in(g, &clear), Ok(()), "{slots:?}");
            let o = g.open.as_ref().expect("an open frame");
            assert_eq!(o.frame.more_clears[0], Some([1.0, 0.0, 0.0, 1.0]), "{slots:?}: target 1 is cleared");
            assert_eq!(o.frame.preloaded(), 0b01, "{slots:?}: target 0 is drawn back");
            let lead = slots.iter().take_while(|s| s.is_none()).count();
            assert_eq!(o.frame.slot_mask(0b01), 1 << lead, "{slots:?}: target 0's slot");
        }
    });
    let _ = mali_finish();
    // SAFETY: as above.
    unsafe { STATE.get() }.open = None;
}

/// The frame of `slots` (the back end's key of that list) with a program
/// writing outputs `outputs`, cleared and drawn, or (`preload`) started
/// from the targets' old images.
fn frame_of(slots: &[Option<u64>], outputs: u32, preload: bool) -> Built {
    let base = attachment(0).gpu;
    let k = key(&listed(base, slots));
    let more: Vec<Target> = k.more.iter().flatten().map(|m| attachment((m.gpu - base) / 0x4000)).collect();
    let t = attachment((k.gpu - base) / 0x4000);
    assert_eq!((t.row_stride, k.row_stride), (256, 256));
    build(t, &more, empty_slots(&k), outputs, preload).expect("the frame builds")
}

fn render_targets(b: &Built) -> u32 {
    let fbd = b.frame.layout.fbd.unwrap().gpu;
    FramebufferParameters::unpack(b.at(fbd, 64).try_into().unwrap()).unwrap().render_target_count
}

/// Each list's framebuffer and draw: a render target a slot, the GL_NONE
/// ones Mesa's dummy at the running tile-buffer offset; a blend descriptor
/// an output, a target's with `RT` its slot, a GL_NONE slot's and one past
/// the slots off; the render target mask the targets' slots.
#[test]
fn each_output_goes_to_its_draw_buffers_slot() {
    /* two RGBA8 targets side by side: where the second sits in the tile
     * buffer */
    let second = frame_of(&[Some(0), Some(1)], 0b11, false).rt(1).internal_buffer_offset;
    for (slots, outputs, mask) in [(&MRT3[..], 0b111u32, 0b101u32), (&MRT4[..], 0b1111, 0b1010)] {
        let b = frame_of(slots, outputs, false);
        let n = slots.len();
        assert_eq!(render_targets(&b), n as u32, "{slots:?}: a render target a slot");
        let mut offsets = Vec::new();
        for (s, a) in slots.iter().enumerate() {
            let rt = b.rt(s as u64);
            match a {
                Some(a) => {
                    assert!(rt.write_enable, "{slots:?}: slot {s} is written back");
                    assert_eq!(rt.writeback_buffer.base, attachment(*a).gpu, "{slots:?}: slot {s}");
                    assert!(rt.clean_tile_write_enable, "{slots:?}: slot {s} starts from its clear");
                    offsets.push(rt.internal_buffer_offset);
                }
                None => {
                    assert!(!rt.write_enable, "{slots:?}: slot {s} stores nothing");
                    assert_eq!(rt.writeback_buffer.base, 0, "{slots:?}: slot {s} has no memory");
                    assert_eq!(rt.clear, RtClear::default(), "{slots:?}: slot {s} is not cleared");
                }
            }
        }
        /* the dummy takes no tile-buffer room */
        assert_eq!(offsets, [0, second], "{slots:?}: the targets' tile-buffer offsets");

        let d50 = b.d(50);
        assert_eq!(d50 & 63, u64::from(outputs.count_ones()), "{slots:?}: a descriptor an output");
        let blend = |s: usize| b.at((d50 & !63) + (s * Blend::LENGTH) as u64, Blend::LENGTH);
        for s in 0..n {
            if mask >> s & 1 != 0 {
                assert!(blend(s)[1] & 0x2 != 0, "{slots:?}: slot {s}'s blend is enabled");
                assert_eq!(internal(blend(s)).fixed_function.rt, s as u32, "{slots:?}: slot {s} writes RT {s}");
            } else {
                assert!(is_off(blend(s)), "{slots:?}: slot {s} is off: {:02x?}", blend(s));
            }
        }
        let dcd1 = DcdFlags1::unpack(&b.regs[&58].to_le_bytes()).unwrap();
        assert_eq!(dcd1.render_target_mask, mask, "{slots:?}: the targets' slots alone");
    }
    /* an output past the slots ({ATT0, NONE, ATT2} and a program writing
     * outputs 0..3) is off too */
    let b = frame_of(&MRT3, 0b1111, false);
    let d50 = b.d(50);
    assert_eq!(d50 & 63, 4);
    assert!(is_off(b.at((d50 & !63) + 3 * Blend::LENGTH as u64, Blend::LENGTH)), "output 3 goes nowhere");
}

/// A frame that starts from the targets' old images: a blend descriptor a
/// slot, the GL_NONE ones off, each target drawn back opaque into its slot
/// (the back end picks the program of the targets' slots,
/// [`every_slot`], checked above).
#[test]
fn the_preload_draws_each_target_back_into_its_slot() {
    for (slots, mask) in [(&MRT3[..], 0b101u8), (&MRT4[..], 0b1010)] {
        assert_eq!(every_slot(&key(&listed(attachment(0).gpu, slots)), 1), usize::from(mask));
        let b = frame_of(slots, 0, true);
        let fbd = b.frame.layout.fbd.unwrap().gpu;
        let p = FramebufferParameters::unpack(b.at(fbd, 64).try_into().unwrap()).unwrap();
        assert_eq!(p.pre_frame_0, PrePostFrameShaderMode::INTERSECT);
        let dcd = Draw::unpack(b.at(p.frame_shader_dcds, Draw::LENGTH).try_into().unwrap()).unwrap();
        assert_eq!(dcd.blend_count as usize, slots.len(), "{slots:?}: a blend descriptor a slot");
        for s in 0..slots.len() {
            let bd = b.at(dcd.blend + 16 * s as u64, 16);
            if mask >> s & 1 != 0 {
                assert!(bd[1] & 0x2 != 0 && internal(bd).mode == BlendMode::OPAQUE, "{slots:?}: slot {s} opaque");
                assert_eq!(internal(bd).fixed_function.rt, s as u32, "{slots:?}: into RT {s}");
            } else {
                assert!(is_off(bd), "{slots:?}: slot {s} is not drawn back");
            }
        }
    }
}
