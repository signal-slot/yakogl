// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! `src/vivante/ts.rs` and `early_z.rs` register addresses and fields pinned
//! to literals copied from Mesa 26.2.1's etnaviv headers.
//!
//! `third_party/mesa-26.2.1` holds no etnaviv header; the unchanged Mesa
//! copies the driver builds against are `driver/src/vivante/hw/state_3d.xml.h`
//! and `state.xml.h` (README.md there). Each literal below is copied from one
//! of them; the comment names the macro. Nothing is parsed at test time
//! (`gc_tiled_regs_mesa.rs` does that).
//!
//! Run: `cargo test --no-default-features --features host-test,gpu-vivante
//! --test gc_tiled_regs_ts`.
//!
//! gate: test host-test,gpu-vivante every-declared

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use yakogl::vivante::early_z::{self, early_z, ColorLayout, EarlyZInput};
use yakogl::vivante::ts::{self, TsMemConfig};

// state_3d.xml.h: VIVS_RA_EARLY_DEPTH_{TEST_ENABLE,FORWARD_Z,FORWARD_W,WRITE_DISABLE},
// VIVS_PE_DEPTH_CONFIG_{EARLY_Z,DISABLE_ZS}.
const H_RA_TEST_ENABLE: u32 = 0x00000001;
const H_RA_FORWARD_Z: u32 = 0x01000000;
const H_RA_FORWARD_W: u32 = 0x04000000;
const H_RA_WRITE_DISABLE: u32 = 0x10000000;
const H_PE_EARLY_Z: u32 = 0x00010000;
const H_PE_DISABLE_ZS: u32 = 0x01000000;
// Bits Mesa's RA_EARLY_DEPTH word always carries (etnaviv_state.c:1055),
// which the header has no macro for.
const MESA_RA_BASE: u32 = 0x30;

#[test]
fn ts_register_addresses() {
    // state_3d.xml.h
    assert_eq!(ts::PE_MEM_CONFIG, 0x000014bc); // VIVS_PE_MEM_CONFIG
    assert_eq!(ts::RS_CLEAR_CONTROL, 0x0000163c); // VIVS_RS_CLEAR_CONTROL
    assert_eq!(ts::TS_FLUSH_CACHE, 0x00001650); // VIVS_TS_FLUSH_CACHE
    assert_eq!(ts::TS_MEM_CONFIG, 0x00001654); // VIVS_TS_MEM_CONFIG
    assert_eq!(ts::TS_COLOR_STATUS_BASE, 0x00001658); // VIVS_TS_COLOR_STATUS_BASE
    assert_eq!(ts::TS_COLOR_SURFACE_BASE, 0x0000165c); // VIVS_TS_COLOR_SURFACE_BASE
    assert_eq!(ts::TS_COLOR_CLEAR_VALUE, 0x00001660); // VIVS_TS_COLOR_CLEAR_VALUE
    assert_eq!(ts::TS_COLOR_AUTO_DISABLE_COUNT, 0x00001674); // VIVS_TS_COLOR_AUTO_DISABLE_COUNT
    assert_eq!(ts::TS_COLOR_CLEAR_VALUE_EXT, 0x000016bc); // VIVS_TS_COLOR_CLEAR_VALUE_EXT
}

#[test]
fn rs_register_addresses() {
    // state_3d.xml.h
    assert_eq!(ts::RS_KICKER, 0x00001600); // VIVS_RS_KICKER
    assert_eq!(ts::RS_CONFIG, 0x00001604); // VIVS_RS_CONFIG
    assert_eq!(ts::RS_SOURCE_STRIDE, 0x0000160c); // VIVS_RS_SOURCE_STRIDE
    assert_eq!(ts::RS_DEST_STRIDE, 0x00001614); // VIVS_RS_DEST_STRIDE
    assert_eq!(ts::RS_WINDOW_SIZE, 0x00001620); // VIVS_RS_WINDOW_SIZE
    assert_eq!(ts::RS_DITHER0, 0x00001630); // VIVS_RS_DITHER(0)
    assert_eq!(ts::RS_FILL_VALUE0, 0x00001640); // VIVS_RS_FILL_VALUE(0)
    assert_eq!(ts::RS_EXTRA_CONFIG, 0x000016a0); // VIVS_RS_EXTRA_CONFIG
    assert_eq!(ts::RS_SINGLE_BUFFER, 0x000016b8); // VIVS_RS_SINGLE_BUFFER
    assert_eq!(ts::RS_PIPE_SOURCE_ADDR0, 0x000016c0); // VIVS_RS_PIPE_SOURCE_ADDR(0)
    assert_eq!(ts::RS_PIPE_DEST_ADDR0, 0x000016e0); // VIVS_RS_PIPE_DEST_ADDR(0)
    assert_eq!(ts::RS_PIPE_OFFSET0, 0x00001700); // VIVS_RS_PIPE_OFFSET(0)
                                                 // state.xml.h
    assert_eq!(ts::GL_SEMAPHORE_TOKEN, 0x00003808); // VIVS_GL_SEMAPHORE_TOKEN
    assert_eq!(ts::GL_FLUSH_CACHE, 0x0000380c); // VIVS_GL_FLUSH_CACHE
    assert_eq!(ts::GL_STALL_TOKEN, 0x00003c00); // VIVS_GL_STALL_TOKEN
}

#[test]
fn ts_field_values() {
    // state_3d.xml.h: VIVS_TS_MEM_CONFIG_*
    assert_eq!(ts::TS_MEM_DEPTH_FAST_CLEAR, 0x00000001); // _DEPTH_FAST_CLEAR
    assert_eq!(ts::TS_MEM_COLOR_FAST_CLEAR, 0x00000002); // _COLOR_FAST_CLEAR
    assert_eq!(ts::TS_MEM_DEPTH_16BPP, 0x00000008); // _DEPTH_16BPP
    assert_eq!(ts::TS_MEM_DEPTH_AUTO_DISABLE, 0x00000010); // _DEPTH_AUTO_DISABLE
    assert_eq!(ts::TS_MEM_COLOR_AUTO_DISABLE, 0x00000020); // _COLOR_AUTO_DISABLE
    assert_eq!(ts::TS_MEM_64BPP_FORMAT, 0x40000000); // _64BPP_FORMAT
                                                     // VIVS_PE_MEM_CONFIG_{COLOR,DEPTH}_TS_MODE__{SHIFT,MASK}
    assert_eq!(ts::PE_MEM_CONFIG_COLOR_TS_MODE_SHIFT, 24);
    assert_eq!(ts::PE_MEM_CONFIG_COLOR_TS_MODE_MASK, 0x01000000);
    assert_eq!(ts::PE_MEM_CONFIG_DEPTH_TS_MODE_SHIFT, 26);
    assert_eq!(ts::PE_MEM_CONFIG_DEPTH_TS_MODE_MASK, 0x04000000);
    // VIVS_RS_CLEAR_CONTROL_BITS__MASK, VIVS_RS_CLEAR_CONTROL_MODE_ENABLED1
    assert_eq!(ts::RS_CLEAR_BITS_MASK, 0x0000ffff);
    assert_eq!(ts::RS_CLEAR_MODE_ENABLED1, 0x00010000);
}

#[test]
fn ts_words() {
    // PE_MEM_CONFIG: COLOR_TS_MODE(1) = 1 << 24, DEPTH_TS_MODE(1) = 1 << 26.
    assert_eq!(ts::pe_mem_config(None, None), 0);
    assert_eq!(ts::pe_mem_config(Some(1), None), 0x01000000);
    assert_eq!(ts::pe_mem_config(Some(0), Some(1)), 0x04000000);
    assert_eq!(ts::pe_mem_config(Some(1), Some(1)), 0x05000000);
    // RS_CLEAR_CONTROL: MODE_ENABLED1 | BITS(x), BITS is 16 bits wide.
    assert_eq!(ts::rs_clear_control(0xffff), 0x0001ffff);
    assert_eq!(ts::rs_clear_control(0x1_ffff), 0x0001ffff);
    // TS_MEM_CONFIG: the colour and depth fast-clear bits and 64bpp.
    let c = TsMemConfig { color_valid: true, depth_valid: true, ..Default::default() };
    assert_eq!(ts::ts_mem_config(c), 0x00000003);
    let c = TsMemConfig {
        color_64bpp: true,
        depth_16bpp: true,
        color_auto_disable: true,
        depth_auto_disable: true,
        ..Default::default()
    };
    assert_eq!(ts::ts_mem_config(c), 0x40000038);
}

#[test]
fn early_z_bits() {
    // VIVS_RA_EARLY_DEPTH_LATE_DEPTH_MSAA (state_3d.xml.h)
    assert_eq!(early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA, 0x02000000);
    let tiled = |writes_z| {
        let i = EarlyZInput {
            depth_enabled: true,
            depth_func_always: false,
            depth_write: true,
            writes_z,
            ..EarlyZInput::gc7000(ColorLayout::Tiled)
        };
        early_z(&i)
    };
    // Early test and write on a tiled target: EARLY_Z | DISABLE_ZS, and
    // RA_EARLY_DEPTH with TEST_ENABLE, FORWARD_Z and FORWARD_W, no WRITE_DISABLE.
    let r = tiled(false);
    assert_eq!(r.pe_bits, H_PE_EARLY_Z | H_PE_DISABLE_ZS);
    assert_eq!(r.pe_bits, 0x01010000);
    assert_eq!(r.ra_word, MESA_RA_BASE | H_RA_FORWARD_Z | H_RA_FORWARD_W | H_RA_TEST_ENABLE);
    assert_eq!(r.ra_word, 0x05000031);
    // The shader writes depth: all late, no PE bits, WRITE_DISABLE set.
    let r = tiled(true);
    assert_eq!(r.pe_bits, 0);
    assert_eq!(r.ra_word, MESA_RA_BASE | H_RA_FORWARD_Z | H_RA_FORWARD_W | H_RA_WRITE_DISABLE);
    // A linear target denies early depth (etnaviv_state.c:1018).
    let r = early_z::draw_early_z(false);
    assert_eq!(r.pe_bits & H_PE_EARLY_Z, 0);
    assert_eq!(r.ra_word & H_RA_TEST_ENABLE, 0);
}
