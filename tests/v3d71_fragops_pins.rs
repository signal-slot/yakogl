// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The V3D 7.1 fragment-op draw state packets where yakogl already agrees
//! with Mesa's v3d driver (fragpin71t), pinned as packed bytes and fields.
//! docs/notes/v3d71-fragops.md lists each packet as Mesa emits it (section 2);
//! this file drives `draw71::translate` with four representative GL states
//! and asserts the packets the note says yakogl emits the same way:
//!
//! * depth LESS with writes on: `CFG_BITS` (section 2.3);
//! * blend SRC_ALPHA / ONE_MINUS_SRC_ALPHA: `BLEND_ENABLES`, `BLEND_CFG`,
//!   and `CFG_BITS`' blend bit (section 2.1);
//! * stencil REPLACE: `STENCIL_CFG`, front and back from one packet, and
//!   `CFG_BITS`' stencil bit (section 2.2);
//! * a partial colour mask: `COLOR_WRITE_MASKS`, a set bit disables the
//!   channel, target 0's nibble in all eight (section 2.1).
//!
//! The expected bytes are worked out by hand from the packet layouts
//! (opcode byte first, then the little-endian fields), not read back from
//! `pack`'s own code.
//!
//! NOT asserted (section 3 of the note, gaps between Mesa and yakogl):
//!
//! * G1 `Z updates enable` under GL_EQUAL in the C job (item g1z71);
//! * G2 mixed-alpha MRT without independent blend (one `BLEND_CFG`, not
//!   Mesa's two);
//! * G3 independent blend and per-target colour masks in the C builder;
//! * G4 `Enable Depth Offset` / `Enable Reverse Facing Primitive` on point
//!   and line draws;
//! * G5 the blend constant colour range (no gap for ES);
//! * G6 no gap (Z clip mode, Z clamp, depth bounds, line rasterization,
//!   provoking vertex, swap_color_rb, dual-source blend);
//! * G7 a blend on a target format without TLB blend (not refused yet);
//! * G8 dirty tracking (the C builder emits all packets on every draw).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_fragops_pins
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![cfg(feature = "gpu-v3d")]
#[path = "../src/v3d/draw71.rs"]
#[allow(dead_code)]
mod draw71;

use draw71::*;

fn base() -> DrawState {
    DrawState::gl_default(64, 64, false, 1)
}

#[test]
fn depth_less_writes_on() {
    let mut d = base();
    d.depth_test = true;
    d.depth_func = Compare::Less;
    d.depth_write = true;
    let p = translate(&d).unwrap();
    assert_eq!(p.cfg.depth_test_function, Compare::Less);
    assert!(p.cfg.z_updates_enable && !p.cfg.blend_enable && !p.cfg.stencil_enable);
    assert_eq!(p.cfg.z_clipping_mode, ZClipMode::MinOneToOne);
    // Z clip 1 (bit 22), Z updates (15), function LESS 1 at 12, forward and
    // reverse facing (0, 1): 0x0040_9003
    assert_eq!(p.cfg.pack(), [96, 0x03, 0x90, 0x40]);
    assert_eq!(p.stencil_count, 0);
    assert_eq!(p.blend_cfg_count, 0);
    assert_eq!(p.blend_enables.mask, 0);
}

#[test]
fn blend_src_alpha_one_minus_src_alpha() {
    let mut d = base();
    d.targets[0].blend_enable = true;
    d.targets[0].blend = BlendEq {
        rgb_mode: BlendMode::Add,
        rgb_src: BlendFactor::SrcAlpha,
        rgb_dst: BlendFactor::InvSrcAlpha,
        alpha_mode: BlendMode::Add,
        alpha_src: BlendFactor::SrcAlpha,
        alpha_dst: BlendFactor::InvSrcAlpha,
    };
    let p = translate(&d).unwrap();
    // depth test off packs ALWAYS (7 at 12) with updates off; Blend enable
    // is bit 19: 0x0040_0000 + 0x8_0000 + 0x7000 + 3
    assert!(p.cfg.blend_enable);
    assert_eq!(p.cfg.depth_test_function, Compare::Always);
    assert!(!p.cfg.z_updates_enable);
    assert_eq!(p.cfg.pack(), [96, 0x03, 0x70, 0x48]);
    // all eight targets, one packet (without independent blend)
    assert_eq!(p.blend_enables.mask, 0xff);
    assert_eq!(p.blend_enables.pack(), [83, 0xff]);
    assert_eq!(p.blend_cfg_count, 1);
    let c = p.blend_cfg[0].unwrap();
    assert_eq!(c.render_target_mask, 0xff);
    assert_eq!(c.color_blend_src_factor, BlendFactor::SrcAlpha);
    assert_eq!(c.color_blend_dst_factor, BlendFactor::InvSrcAlpha);
    assert_eq!(c.alpha_blend_src_factor, BlendFactor::SrcAlpha);
    assert_eq!(c.alpha_blend_dst_factor, BlendFactor::InvSrcAlpha);
    assert_eq!((c.color_blend_mode, c.alpha_blend_mode), (BlendMode::Add, BlendMode::Add));
    // mask 0xff at 24, dst 7 at 20 and 8, src 6 at 16 and 4: 0xff76_0760
    assert_eq!(c.pack(), [84, 0x60, 0x07, 0x76, 0xff]);
}

#[test]
fn stencil_replace() {
    let mut d = base();
    d.stencil_test = true;
    d.stencil_front = StencilFace {
        func: Compare::Always,
        sfail: StencilOp::Keep,
        zfail: StencilOp::Keep,
        zpass: StencilOp::Replace,
        reference: 1,
        value_mask: 0xff,
        write_mask: 0xff,
    };
    let p = translate(&d).unwrap();
    assert!(p.cfg.stencil_enable);
    // + Stencil enable (bit 18): 0x0040_0000 + 0x4_0000 + 0x7000 + 3
    assert_eq!(p.cfg.pack(), [96, 0x03, 0x70, 0x44]);
    // one-sided state: one packet configures both faces
    assert_eq!(p.stencil_count, 1);
    let s = p.stencil[0].unwrap();
    assert!(s.front_config && s.back_config);
    assert_eq!(s.stencil_pass_op, StencilOp::Replace);
    assert_eq!(s.stencil_test_function, Compare::Always);
    assert_eq!((s.stencil_ref_value, s.stencil_test_mask, s.stencil_write_mask), (1, 0xff, 0xff));
    // low word: back (29) and front (28) config, pass op 2 at 25, depth fail
    // KEEP 1 at 22, stencil fail KEEP 1 at 19, ALWAYS 7 at 16, test mask
    // 0xff at 8, ref 1: 0x344f_ff01; then the write mask byte
    assert_eq!(s.pack(), [80, 0x01, 0xff, 0x4f, 0x34, 0xff]);
}

#[test]
fn color_mask_partial() {
    let mut d = base();
    d.targets[0].color_mask = 0b0101; // R and B written, G and A not
    let p = translate(&d).unwrap();
    // a set bit disables: G (bit 1) and A (bit 3) = 0xa, in every nibble
    assert_eq!(p.color_write_masks.mask, 0xaaaa_aaaa);
    assert_eq!(p.color_write_masks.pack(), [87, 0xaa, 0xaa, 0xaa, 0xaa]);
    // blending stays off
    assert_eq!(p.blend_enables.mask, 0);
    assert_eq!(p.blend_cfg_count, 0);

    // the default writes everything
    let p = translate(&base()).unwrap();
    assert_eq!(p.color_write_masks.pack(), [87, 0, 0, 0, 0]);
}
