// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! An XRGB8888 surface (B,G,R,X in memory: a window's, glmark2's on the host
//! harness) on the V3D 7.1 table: glue71 maps it to `fill71::GL_BGRX8`
//! (RGB8's row with `rt71::R_B_SWAP`), and fill71 hands the C job a target
//! whose `r_b_swap` is set, which v3d_job71.c writes into the `R/B swap`
//! bit (20) of its `Load Tile Buffer General` and `Store Tile Buffer
//! General`. That is where Mesa 26.2.1 swaps a B-first surface
//! (`B8G8R8X8_UNORM`, v3dx_format_table.c:62: the RGBA8 tile row, a
//! surface `swap_rb` written to the load and the store); the 7.1
//! render-target config parts carry no swap bit (v3d_packet.xml, the
//! `min_ver="71"` Part1).
//!
//! Pinned here: the swap bit on the target of an XRGB8888 surface, the job
//! otherwise equal to an RGB8 surface's, and the RGBA8888 path unchanged
//! (no swap, its row and descriptors as before).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-v3d,shaderc-online,no-shader-table --test v3d71_xrgb_swap
//! ```
//!
//! gate: test host-test,gpu-v3d,shaderc-online,no-shader-table
#![allow(dead_code)]

/// The GL core's back-end types: glue71 reads `crate::backend`.
mod backend {
    pub use yakogl::backend::*;
}

#[path = "../src/v3d/admit71.rs"]
mod admit71;
#[path = "../src/v3d/attr71.rs"]
#[allow(clippy::if_same_then_else)]
mod attr71;
#[path = "../src/v3d/clearplan71.rs"]
mod clearplan71;
#[path = "../src/v3d/draw71.rs"]
mod draw71;
#[path = "../src/v3d/ffi71.rs"]
mod ffi71;
#[path = "../src/v3d/fill71.rs"]
mod fill71;
#[path = "../src/v3d/format71.rs"]
mod format71;
#[path = "../src/v3d/frame71.rs"]
mod frame71;
#[path = "../src/v3d/glue71.rs"]
mod glue71;
#[path = "../src/v3d/ident71.rs"]
mod ident71;
#[path = "../src/v3d/limits71.rs"]
mod limits71;
#[path = "../src/v3d/prim71.rs"]
mod prim71;
#[path = "../src/v3d/record71.rs"]
mod record71;
#[path = "../src/v3d/rt71.rs"]
#[allow(clippy::eq_op)]
mod rt71;
#[path = "../src/v3d/uniform71.rs"]
mod uniform71;
#[path = "../src/v3d/zskeep71.rs"]
mod zskeep71;

use backend::*;
use fill71::{ClearQuad, ColorBuffer, FilledJob, History, Op, Program};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");
const RT: u32 = 0x100_0000;
const TILE: u32 = 0x40_0000;
const VTX: u32 = 0x30_0000;
const SIZE: u32 = 64;

fn read(rel: &str) -> String {
    std::fs::read_to_string(format!("{ROOT}/{rel}")).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/* ---- rt71: the swap is a flag on the format value -------------------------- */

#[test]
fn the_swap_flag_keeps_the_unswapped_row_on_mesas_b_first_formats() {
    assert_eq!(rt71::R_B_SWAP, 1 << 16, "above every GLES enum");
    for gl in [fill71::GL_RGBA8, fill71::GL_RGB8, fill71::GL_SRGB8_ALPHA8] {
        assert_eq!(rt71::split_r_b_swap(gl), (gl, false));
        assert_eq!(rt71::split_r_b_swap(gl | rt71::R_B_SWAP), (gl, true));
        assert_eq!(rt71::rt_format71(gl | rt71::R_B_SWAP), rt71::rt_format71(gl), "{gl:#x}");
        assert_eq!(fill71::color_format(gl | rt71::R_B_SWAP).unwrap(), fill71::color_format(gl).unwrap());
    }
    // B5G6R5 is the one B-first format Mesa does not swap; no other
    // format has a swapped form here
    for gl in [0x8D62 /* RGB565 */, 0x881A /* RGBA16F */, 0x8D7C /* RGBA8UI */, 0] {
        assert_eq!(rt71::rt_format71(gl | rt71::R_B_SWAP), Err(rt71::Refusal71::UnknownFormat), "{gl:#x}");
        assert!(fill71::color_format(gl | rt71::R_B_SWAP).is_err(), "{gl:#x}");
    }
    assert_eq!(fill71::GL_BGRX8, fill71::GL_RGB8 | rt71::R_B_SWAP);
    assert!(!fill71::color_format(fill71::GL_BGRX8).unwrap().has_alpha, "B8G8R8X8 reads alpha 1");
    assert!(
        rt71::PART1_FIELDS.iter().all(|(name, _, _)| !name.contains("swap")),
        "the 7.1 render-target config has no swap bit"
    );
}

/* ---- glue71: XRGB8888 is BGRX8, RGBA8888 as before -------------------------- */

fn window(format: u8, alpha_bits: u8) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    (d.target_gpu, d.target_w, d.target_h, d.target_format, d.target_alpha_bits) =
        (RT as u64, SIZE, SIZE, format, alpha_bits);
    d
}

#[test]
fn glue71_maps_xrgb8888_to_bgrx8_and_rgba8888_as_before() {
    for alpha in [0, 8] {
        assert_eq!(glue71::gl_format(GLES_SURF_XRGB8888, alpha).unwrap(), fill71::GL_BGRX8, "alpha bits {alpha}");
    }
    assert_eq!(glue71::gl_format(GLES_SURF_RGBA8888, 8).unwrap(), fill71::GL_RGBA8);
    assert_eq!(glue71::gl_format(GLES_SURF_RGBA8888, 0).unwrap(), fill71::GL_RGB8);
    assert!(glue71::GLUE71_REFUSALS.iter().all(|r| !r.contains("R/B swap")));

    let f = glue71::frame(&window(GLES_SURF_XRGB8888, 0), glue71::DsPlace::default()).unwrap();
    let rgba = glue71::frame(&window(GLES_SURF_RGBA8888, 8), glue71::DsPlace::default()).unwrap();
    assert_eq!((f.n, f.width, f.height, f.colors[0].gl_format), (1, SIZE, SIZE, fill71::GL_BGRX8));
    let c = rgba.colors[0];
    assert_eq!(
        (c.gl_format, c.address, c.memory_format, c.height_in_ub_or_stride),
        (fill71::GL_RGBA8, RT, ffi71::V3D_MEMORY_FORMAT_RASTER, SIZE * 4),
        "the RGBA8888 surface's colour buffer"
    );
    assert_eq!(f.colors[0], ColorBuffer { gl_format: fill71::GL_BGRX8, ..c }, "only the format differs");
}

/* ---- fill71: the job's target carries the swap ------------------------------ */

fn clear_quad() -> ClearQuad<'static> {
    static P: std::sync::OnceLock<Program<'static>> = std::sync::OnceLock::new();
    let program = P.get_or_init(|| Program {
        desc: record71::DrawDesc::default(),
        cs_reads: [0; attr71::MAX_ATTRS],
        vs_reads: [0; attr71::MAX_ATTRS],
        cs_vcm_cache_size: 0,
        vs_vcm_cache_size: 0,
        separate_segments: false,
        varyings: fill71::VaryingFlags::default(),
        discards: false,
        fs_uniforms: &[],
        vs_uniforms: &[],
        cs_uniforms: &[],
    });
    let mut attr = attr71::Attr::disabled();
    (attr.enabled, attr.buffer_addr, attr.stride) = (true, VTX, 16);
    ClearQuad { program, attr, dummy_addr: VTX }
}

/// A full `glClear(GL_COLOR_BUFFER_BIT)` of a window of this GL format,
/// through glue71's frame for that surface.
fn cleared(format: u8, alpha_bits: u8) -> Vec<FilledJob> {
    let mut d = window(format, alpha_bits);
    (d.do_clear, d.clear_rgba) = (true, [0.25, 0.5, 0.75, 1.0]);
    let f = glue71::frame(&d, glue71::DsPlace::default()).unwrap();
    let ops = [Op::Clear(glue71::clear(&d).unwrap())];
    fill71::fill(&f.framebuffer(TILE), record71::BCM2712_D0, &History::NEW, &clear_quad(), &ops).unwrap()
}

#[test]
fn an_xrgb8888_surface_is_loaded_and_stored_with_the_r_b_swap() {
    let x = cleared(GLES_SURF_XRGB8888, 0);
    assert_eq!(x.len(), 1);
    let rt = x[0].target.rt[0];
    assert_eq!(
        (rt.address, rt.format, rt.r_b_swap, rt.force_alpha_1),
        (RT, ffi71::V3D_OUTPUT_IMAGE_FORMAT_RGBA8, true, true),
        "RGBA8 image format, R/B swapped, alpha read as 1"
    );
    // everything else is the RGB8 surface's job
    let mut rgb8 = cleared(GLES_SURF_RGBA8888, 0);
    assert!(!rgb8[0].target.rt[0].r_b_swap);
    rgb8[0].target.rt[0].r_b_swap = true;
    assert_eq!(format!("{:?}", rgb8), format!("{:?}", x));
}

#[test]
fn an_rgba8888_surface_keeps_its_descriptors() {
    let j = cleared(GLES_SURF_RGBA8888, 8);
    assert_eq!(j.len(), 1);
    let t = j[0].target;
    assert_eq!((t.width, t.height, t.tile_alloc, t.rts), (SIZE, SIZE, TILE, 1));
    assert_eq!(
        t.rt[0],
        ffi71::V3dJob71Rt {
            address: RT,
            format: ffi71::V3D_OUTPUT_IMAGE_FORMAT_RGBA8,
            memory_format: ffi71::V3D_MEMORY_FORMAT_RASTER,
            height_in_ub_or_stride: SIZE * 4,
            r_b_swap: false,
            force_alpha_1: false,
            pad: [0; 2],
        }
    );
    // the clear colour is the same RGBA8 word for both: the tile buffer is
    // R,G,B,A whatever the memory order (Mesa's swap_color_rb is never set)
    assert_eq!(j[0].clear.color[0], cleared(GLES_SURF_XRGB8888, 0)[0].clear.color[0]);
    assert_eq!(j[0].clear.color[0][0], 0xffbf_8040, "R 0x40, G 0x80, B 0xbf, A 0xff from the low byte");
}

/* ---- the packets: bit 20 of the load and the store ------------------------- */

fn surface(swap: bool) -> frame71::Surface71 {
    frame71::Surface71 {
        format: ffi71::V3D_OUTPUT_IMAGE_FORMAT_RGBA8 as u8,
        memory_format: ffi71::V3D_MEMORY_FORMAT_RASTER as u8,
        height_in_ub_or_stride: SIZE * 4,
        address: RT,
        r_b_swap: swap,
        height: SIZE,
        ..Default::default()
    }
}

#[test]
fn the_swap_is_bit_20_of_the_load_and_the_store_and_v3d_job71_writes_it() {
    let store = |swap| frame71::Transfer71 { buffer: 0, surface: surface(swap) }.pack_store().unwrap();
    let load = |swap| {
        let mut s = surface(swap);
        s.force_alpha_1 = true;
        frame71::Transfer71 { buffer: 0, surface: s }.pack_load().unwrap()
    };
    // byte 0 is the packet code; payload bit 20 is byte 3, bit 4
    for (plain, swapped) in [(store(false), store(true)), (load(false), load(true))] {
        assert_eq!(plain[3] & 0x10, 0, "unswapped: bit 20 clear");
        let mut x = plain;
        x[3] |= 0x10;
        assert_eq!(x, swapped, "the swap is bit 20 alone");
    }
    // the C job copies the target's swap into both packets
    let c = read("driver/src/v3d/v3d_job71.c");
    assert!(c.contains("ld.r_b_swap = rt->r_b_swap;"), "v3d_job71.c: the load's R/B swap");
    assert!(c.contains("st.r_b_swap = rt->r_b_swap;"), "v3d_job71.c: the store's R/B swap");
}
