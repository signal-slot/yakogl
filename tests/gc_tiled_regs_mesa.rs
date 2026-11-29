// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The TS, RS, early-depth and PE register words of `src/vivante/ts.rs`,
//! `early_z.rs`, `pe_zs.rs` and `pe_overwrite.rs` against the etnaviv rnndb
//! headers in the tree (plan #355, after the investigation
//! tiled-regs-mesa-xcheck, which found no mismatch by hand).
//!
//! The headers are `driver/src/vivante/hw/{state,state_3d,common,
//! common_3d}.xml.h`: the files Mesa ships in `src/etnaviv/hw/`, copied
//! unchanged but for an SPDX line (`driver/src/vivante/hw/README.md`).
//! `third_party/mesa-26.2.1` does not carry the etnaviv headers. They are
//! read at test time and their `#define` lines parsed by name, so a value in
//! this file is never a copy of a header value: only the names are.
//!
//! - `ts.rs` keeps its addresses and bits as `pub const`: each is compared
//!   with the header's define, and `pe_mem_config` and `rs_clear_control`
//!   with the header's field macros.
//! - `early_z.rs` takes its bits from `regs.rs` in private: the `pe_bits`
//!   and `ra_word` that `early_z` gives are compared with words built from
//!   the header. `GC_RA_EARLY_DEPTH_BASE` (0x30, a blob value) has no header
//!   name; the test says so and checks that no named field overlaps it.
//! - `pe_zs.rs` and `pe_overwrite.rs` give fields, not words (`disable_zs`,
//!   `depth_write`, `depth_func`; `components`, `overwrite`). The test
//!   places them with the header's `PE_DEPTH_CONFIG`, `PE_COLOR_FORMAT` and
//!   `PE_HALTI5_RT_COLORMASK` fields and compares with the words the
//!   modules' own documentation quotes from Mesa's streams, and checks that
//!   every `components` value fits the header's field.
//!
//! Run with:
//!   cargo test --no-default-features \
//!       --features host-test,gpu-vivante,shaderc-online,test-knobs \
//!       --test gc_tiled_regs_mesa

#![cfg(all(feature = "host-test", feature = "gpu-vivante"))]

use std::collections::BTreeMap;
use std::sync::OnceLock;

use yakogl::vivante::early_z::{self, ColorLayout, EarlyZInput, StencilFace};
use yakogl::vivante::pe_overwrite::{pe_color, PeTarget};
use yakogl::vivante::pe_zs::{pe_zs, ZsFunc, ZsInput};
use yakogl::vivante::ts;

const HEADERS: [&str; 4] = ["state.xml.h", "state_3d.xml.h", "common.xml.h", "common_3d.xml.h"];

/// One `#define`: a plain number, or an array register `(base + stride*(i0))`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Def {
    Value(u32),
    Array { base: u32, stride: u32 },
}

fn num(s: &str) -> Option<u32> {
    match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

/// Parses the `#define NAME value` and `#define NAME(i0) (base + 0xN*(i0))`
/// lines of one header. Field macros (`NAME(x)`) are left out: the test
/// builds fields from `__MASK` and `__SHIFT`.
fn parse(text: &str, into: &mut BTreeMap<String, Def>) {
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("#define") else { continue };
        let mut it = rest.split_whitespace();
        let Some(name) = it.next() else { continue };
        let body: Vec<&str> = it.collect();
        let def = if let Some(n) = name.strip_suffix("(i0)") {
            // (0x00001630 + 0x4*(i0))
            let [base, "+", stride] = body[..] else { continue };
            let (Some(base), Some(stride)) =
                (num(base.trim_start_matches('(')), stride.strip_suffix("*(i0))").and_then(num))
            else {
                continue;
            };
            (n, Def::Array { base, stride })
        } else {
            let [v] = body[..] else { continue };
            let Some(v) = num(v) else { continue };
            (name, Def::Value(v))
        };
        let old = into.insert(def.0.to_string(), def.1);
        assert!(old.is_none() || old == Some(def.1), "{} is defined twice with different values", def.0);
    }
}

fn defs() -> &'static BTreeMap<String, Def> {
    static DEFS: OnceLock<BTreeMap<String, Def>> = OnceLock::new();
    DEFS.get_or_init(|| {
        let mut m = BTreeMap::new();
        for h in HEADERS {
            let path = format!("{}/driver/src/vivante/hw/{h}", env!("CARGO_MANIFEST_DIR"));
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            parse(&text, &mut m);
        }
        m
    })
}

/// The value of `#define <name>`.
fn h(name: &str) -> u32 {
    match defs().get(name) {
        Some(Def::Value(v)) => *v,
        other => panic!("{name}: no plain #define in the rnndb headers ({other:?})"),
    }
}

/// Element `i` of the array register `<name>(i0)`.
fn h_at(name: &str, i: u32) -> u32 {
    match defs().get(name) {
        Some(Def::Array { base, stride }) => base + stride * i,
        other => panic!("{name}(i0): no array #define in the rnndb headers ({other:?})"),
    }
}

/// The header's `<name>(x)` field macro: `(x << __SHIFT) & __MASK`.
fn field(name: &str, x: u32) -> u32 {
    (x << h(&format!("{name}__SHIFT"))) & h(&format!("{name}__MASK"))
}

/// The field's width as a value mask (`__MASK >> __SHIFT`).
fn field_max(name: &str) -> u32 {
    h(&format!("{name}__MASK")) >> h(&format!("{name}__SHIFT"))
}

#[test]
fn the_parser_reads_the_three_define_shapes() {
    // One of each shape, so a parser that silently skips lines fails here
    // and not as "no #define" somewhere else.
    assert!(matches!(defs().get("VIVS_TS_MEM_CONFIG"), Some(Def::Value(_))));
    assert!(matches!(defs().get("VIVS_PE_MEM_CONFIG_COLOR_TS_MODE__SHIFT"), Some(Def::Value(_))));
    assert!(matches!(defs().get("VIVS_RS_DITHER"), Some(Def::Array { .. })));
    assert!(!defs().contains_key("VIVS_PE_MEM_CONFIG_COLOR_TS_MODE(x)"));
    assert!(defs().len() > 1000, "only {} defines parsed", defs().len());
}

// --- ts.rs -----------------------------------------------------------------

#[test]
fn ts_register_addresses() {
    for (name, ours) in [
        ("VIVS_PE_MEM_CONFIG", ts::PE_MEM_CONFIG),
        ("VIVS_TS_FLUSH_CACHE", ts::TS_FLUSH_CACHE),
        ("VIVS_TS_MEM_CONFIG", ts::TS_MEM_CONFIG),
        ("VIVS_TS_COLOR_STATUS_BASE", ts::TS_COLOR_STATUS_BASE),
        ("VIVS_TS_COLOR_SURFACE_BASE", ts::TS_COLOR_SURFACE_BASE),
        ("VIVS_TS_COLOR_CLEAR_VALUE", ts::TS_COLOR_CLEAR_VALUE),
        ("VIVS_TS_COLOR_AUTO_DISABLE_COUNT", ts::TS_COLOR_AUTO_DISABLE_COUNT),
        ("VIVS_TS_COLOR_CLEAR_VALUE_EXT", ts::TS_COLOR_CLEAR_VALUE_EXT),
        ("VIVS_RS_KICKER", ts::RS_KICKER),
        ("VIVS_RS_CONFIG", ts::RS_CONFIG),
        ("VIVS_RS_SOURCE_STRIDE", ts::RS_SOURCE_STRIDE),
        ("VIVS_RS_DEST_STRIDE", ts::RS_DEST_STRIDE),
        ("VIVS_RS_WINDOW_SIZE", ts::RS_WINDOW_SIZE),
        ("VIVS_RS_CLEAR_CONTROL", ts::RS_CLEAR_CONTROL),
        ("VIVS_RS_EXTRA_CONFIG", ts::RS_EXTRA_CONFIG),
        ("VIVS_RS_SINGLE_BUFFER", ts::RS_SINGLE_BUFFER),
        ("VIVS_GL_FLUSH_CACHE", ts::GL_FLUSH_CACHE),
        ("VIVS_GL_SEMAPHORE_TOKEN", ts::GL_SEMAPHORE_TOKEN),
        ("VIVS_GL_STALL_TOKEN", ts::GL_STALL_TOKEN),
    ] {
        assert_eq!(ours, h(name), "ts.rs address against {name}");
    }
    for (name, ours) in [
        ("VIVS_RS_DITHER", ts::RS_DITHER0),
        ("VIVS_RS_FILL_VALUE", ts::RS_FILL_VALUE0),
        ("VIVS_RS_PIPE_SOURCE_ADDR", ts::RS_PIPE_SOURCE_ADDR0),
        ("VIVS_RS_PIPE_DEST_ADDR", ts::RS_PIPE_DEST_ADDR0),
        ("VIVS_RS_PIPE_OFFSET", ts::RS_PIPE_OFFSET0),
    ] {
        assert_eq!(ours, h_at(name, 0), "ts.rs address against {name}(0)");
        // ts.rs's comments say the next element follows at +4.
        assert_eq!(h_at(name, 1), ours + 4, "{name}(1)");
    }
    assert_eq!(h("VIVS_RS_DITHER__LEN"), 2);
    assert_eq!(h("VIVS_RS_FILL_VALUE__LEN"), 4);
}

#[test]
fn ts_bits_and_fields() {
    for (name, ours) in [
        ("VIVS_PE_MEM_CONFIG_COLOR_TS_MODE__SHIFT", ts::PE_MEM_CONFIG_COLOR_TS_MODE_SHIFT),
        ("VIVS_PE_MEM_CONFIG_COLOR_TS_MODE__MASK", ts::PE_MEM_CONFIG_COLOR_TS_MODE_MASK),
        ("VIVS_PE_MEM_CONFIG_DEPTH_TS_MODE__SHIFT", ts::PE_MEM_CONFIG_DEPTH_TS_MODE_SHIFT),
        ("VIVS_PE_MEM_CONFIG_DEPTH_TS_MODE__MASK", ts::PE_MEM_CONFIG_DEPTH_TS_MODE_MASK),
        ("VIVS_TS_MEM_CONFIG_DEPTH_FAST_CLEAR", ts::TS_MEM_DEPTH_FAST_CLEAR),
        ("VIVS_TS_MEM_CONFIG_COLOR_FAST_CLEAR", ts::TS_MEM_COLOR_FAST_CLEAR),
        ("VIVS_TS_MEM_CONFIG_DEPTH_16BPP", ts::TS_MEM_DEPTH_16BPP),
        ("VIVS_TS_MEM_CONFIG_DEPTH_AUTO_DISABLE", ts::TS_MEM_DEPTH_AUTO_DISABLE),
        ("VIVS_TS_MEM_CONFIG_COLOR_AUTO_DISABLE", ts::TS_MEM_COLOR_AUTO_DISABLE),
        ("VIVS_TS_MEM_CONFIG_64BPP_FORMAT", ts::TS_MEM_64BPP_FORMAT),
        ("VIVS_TS_MEM_CONFIG_COLOR_COMPRESSION", ts::TS_MEM_COLOR_COMPRESSION),
        ("VIVS_TS_FLUSH_CACHE_FLUSH", ts::TS_FLUSH),
        ("VIVS_RS_CLEAR_CONTROL_BITS__MASK", ts::RS_CLEAR_BITS_MASK),
        ("VIVS_RS_CLEAR_CONTROL_MODE_ENABLED1", ts::RS_CLEAR_MODE_ENABLED1),
        ("VIVS_RS_SINGLE_BUFFER_ENABLE", ts::RS_SINGLE_BUFFER_ENABLE),
        ("VIVS_RS_CONFIG_SOURCE_TILED", ts::RS_CONFIG_SOURCE_TILED),
        ("VIVS_RS_CONFIG_DEST_TILED", ts::RS_CONFIG_DEST_TILED),
        ("VIVS_RS_SOURCE_STRIDE_TILING", ts::RS_STRIDE_TILING),
        ("VIVS_RS_DEST_STRIDE_TILING", ts::RS_STRIDE_TILING),
        ("VIVS_RS_SOURCE_STRIDE_SUPER_TILED_NEW", ts::RS_STRIDE_SUPER_TILED_NEW),
        ("VIVS_RS_DEST_STRIDE_SUPER_TILED_NEW", ts::RS_STRIDE_SUPER_TILED_NEW),
        ("VIVS_RS_SOURCE_STRIDE_TS_MODE__MASK", ts::RS_SOURCE_STRIDE_TS_MODE),
        ("RS_FORMAT_A8R8G8B8", ts::RS_FORMAT_A8R8G8B8),
        ("TS_MODE_128B", ts::TS_MODE_128B),
        ("TS_MODE_256B", ts::TS_MODE_256B),
    ] {
        assert_eq!(ours, h(name), "ts.rs value against {name}");
    }
    assert_eq!(h("VIVS_RS_CLEAR_CONTROL_BITS__SHIFT"), 0);
    assert_eq!(ts::RS_SOURCE_STRIDE_TS_MODE, field("VIVS_RS_SOURCE_STRIDE_TS_MODE", h("TS_MODE_256B")));
    assert_eq!(ts::TS_MEM_COLOR_COMPRESSION_FORMAT_3, field("VIVS_TS_MEM_CONFIG_COLOR_COMPRESSION_FORMAT", 3));
    assert_eq!(ts::GL_FLUSH_COLOR_DEPTH, h("VIVS_GL_FLUSH_CACHE_DEPTH") | h("VIVS_GL_FLUSH_CACHE_COLOR"));
    // FROM the RA TO the PE, the same layout in the semaphore and the stall.
    for reg in ["VIVS_GL_SEMAPHORE_TOKEN", "VIVS_GL_STALL_TOKEN"] {
        let word =
            field(&format!("{reg}_FROM"), h("SYNC_RECIPIENT_RA")) | field(&format!("{reg}_TO"), h("SYNC_RECIPIENT_PE"));
        assert_eq!(ts::STALL_RA_PE, word, "{reg}");
    }
    // PROBE_FILL_CONFIG: A8R8G8B8 to A8R8G8B8, destination tiled.
    let a8 = h("RS_FORMAT_A8R8G8B8");
    assert_eq!(
        ts::PROBE_FILL_CONFIG,
        field("VIVS_RS_CONFIG_SOURCE_FORMAT", a8)
            | field("VIVS_RS_CONFIG_DEST_FORMAT", a8)
            | h("VIVS_RS_CONFIG_DEST_TILED")
    );
}

#[test]
fn ts_words_through_the_public_functions() {
    let c = |m| field("VIVS_PE_MEM_CONFIG_COLOR_TS_MODE", m);
    let d = |m| field("VIVS_PE_MEM_CONFIG_DEPTH_TS_MODE", m);
    assert_eq!(ts::pe_mem_config(None, None), 0);
    for cm in [None, Some(h("TS_MODE_128B")), Some(h("TS_MODE_256B"))] {
        for dm in [None, Some(h("TS_MODE_128B")), Some(h("TS_MODE_256B"))] {
            assert_eq!(ts::pe_mem_config(cm, dm), cm.map_or(0, c) | dm.map_or(0, d), "pe_mem_config({cm:?}, {dm:?})");
        }
    }
    assert_ne!(ts::pe_mem_config(Some(ts::TS_MODE_256B), None), 0);
    assert_ne!(ts::pe_mem_config(None, Some(ts::TS_MODE_256B)), 0);

    for bits in [0, 0x1111, 0xeeee, 0xffff, 0x1_ffff] {
        assert_eq!(
            ts::rs_clear_control(bits),
            h("VIVS_RS_CLEAR_CONTROL_MODE_ENABLED1") | field("VIVS_RS_CLEAR_CONTROL_BITS", bits),
            "rs_clear_control({bits:#x})"
        );
    }
    assert_eq!(ts::rs_clear_control(0) & !h("VIVS_RS_CLEAR_CONTROL_MODE__MASK"), 0);
}

// --- early_z.rs ------------------------------------------------------------

/// `GC_RA_EARLY_DEPTH_BASE` of regs.rs: a blob value with no rnndb name.
const RA_BASE_UNNAMED: u32 = 0x30;

#[test]
fn early_z_words() {
    assert_eq!(early_z::RA_EARLY_DEPTH_LATE_DEPTH_MSAA, h("VIVS_RA_EARLY_DEPTH_LATE_DEPTH_MSAA"));

    let pe_ez = h("VIVS_PE_DEPTH_CONFIG_EARLY_Z");
    let pe_nozs = h("VIVS_PE_DEPTH_CONFIG_DISABLE_ZS");
    let test = h("VIVS_RA_EARLY_DEPTH_TEST_ENABLE");
    let fwd = h("VIVS_RA_EARLY_DEPTH_FORWARD_Z") | h("VIVS_RA_EARLY_DEPTH_FORWARD_W");
    let wd = h("VIVS_RA_EARLY_DEPTH_WRITE_DISABLE");
    let msaa = h("VIVS_RA_EARLY_DEPTH_LATE_DEPTH_MSAA");

    // The unnamed base bits overlap no named RA_EARLY_DEPTH bit.
    assert_eq!(RA_BASE_UNNAMED & (test | fwd | wd | msaa), 0);
    for (name, def) in defs() {
        if let (Some(_), Def::Value(v)) = (name.strip_prefix("VIVS_RA_EARLY_DEPTH_"), def) {
            assert_eq!(v & RA_BASE_UNNAMED, 0, "{name} overlaps the unnamed base bits");
        }
    }

    let tiled = EarlyZInput::gc7000(ColorLayout::Tiled);
    let linear = EarlyZInput::gc7000(ColorLayout::Linear);
    let depth =
        |i: EarlyZInput, write| EarlyZInput { depth_enabled: true, depth_func_always: false, depth_write: write, ..i };
    let replace = StencilFace { enabled: true, func_always: true, ops_keep: false };

    // (input, PE bits, RA word without the unnamed base), each from the
    // header's names alone.
    let cases = [
        // nothing on: no early test, no ZS stage, the RA writes nothing
        ("idle, tiled", tiled, pe_nozs, fwd | wd),
        ("idle, linear", linear, pe_nozs, fwd | wd),
        // test and write, tiled: both early
        ("test+write, tiled", depth(tiled, true), pe_ez | pe_nozs, test | fwd),
        // test only, tiled: early test, RA write disabled
        ("test only, tiled", depth(tiled, false), pe_ez | pe_nozs, test | fwd | wd),
        // linear: everything late
        ("test+write, linear", depth(linear, true), 0, fwd | wd),
        // late on a multisampled target
        ("test+write, linear, msaa", EarlyZInput { msaa: true, ..depth(linear, true) }, 0, fwd | wd | msaa),
        // a program that writes depth: late
        ("writes_z, tiled", EarlyZInput { writes_z: true, ..depth(tiled, true) }, 0, fwd | wd),
        // discard: the write is late, the test stays early
        ("discard, tiled", EarlyZInput { uses_discard: true, ..depth(tiled, true) }, pe_ez, test | fwd | wd),
        // a stencil write with the early write: both early
        (
            "stencil replace, tiled",
            EarlyZInput { stencil: [replace, StencilFace::default()], ..depth(tiled, false) },
            pe_ez | pe_nozs,
            test | fwd,
        ),
        // no RA depth write on the core: no forward bits at all
        ("no ra_write_depth", EarlyZInput { ra_write_depth: false, ..depth(tiled, true) }, pe_ez, test),
    ];
    for (what, input, pe, ra) in cases {
        let got = early_z::early_z(&input);
        assert_eq!(got.pe_bits, pe, "{what}: PE_DEPTH_CONFIG bits");
        assert_eq!(got.ra_word & RA_BASE_UNNAMED, RA_BASE_UNNAMED, "{what}: the base bits");
        assert_eq!(got.ra_word & !RA_BASE_UNNAMED, ra, "{what}: RA_EARLY_DEPTH");
    }

    // The back end's own entry point (a linear target).
    let d = early_z::draw_early_z(false);
    assert_eq!((d.pe_bits, d.ra_word & !RA_BASE_UNNAMED), (pe_nozs, fwd | wd));
}

// --- pe_zs.rs --------------------------------------------------------------

/// `PE_DEPTH_CONFIG`'s depth-function, write and disable fields for a
/// `pe_zs` answer, placed with the header's fields. `gl_func` stands for the
/// glDepthFunc value the back end would put in the field.
fn zs_word(z: ZsInput, gl_func: u32) -> u32 {
    let o = pe_zs(z);
    // COMPARE_FUNC_ALWAYS is 7: every bit of the 3-bit field.
    let always = field_max("VIVS_PE_DEPTH_CONFIG_DEPTH_FUNC");
    let func = match o.depth_func {
        ZsFunc::Always => always,
        ZsFunc::Gl => gl_func,
    };
    field("VIVS_PE_DEPTH_CONFIG_DEPTH_FUNC", func)
        | if o.depth_write { h("VIVS_PE_DEPTH_CONFIG_WRITE_ENABLE") } else { 0 }
        | if o.disable_zs { h("VIVS_PE_DEPTH_CONFIG_DISABLE_ZS") } else { 0 }
}

#[test]
fn pe_zs_fields_make_the_words_its_documentation_quotes() {
    assert_eq!(field_max("VIVS_PE_DEPTH_CONFIG_DEPTH_FUNC"), 7, "ALWAYS (7) is the whole field");
    // The three fields pe_zs answers for are disjoint in the header.
    let (f, w, d) = (
        h("VIVS_PE_DEPTH_CONFIG_DEPTH_FUNC__MASK"),
        h("VIVS_PE_DEPTH_CONFIG_WRITE_ENABLE"),
        h("VIVS_PE_DEPTH_CONFIG_DISABLE_ZS"),
    );
    assert_eq!((f & w, f & d, w & d), (0, 0, 0));
    assert_eq!((w.count_ones(), d.count_ones()), (1, 1));

    // pe_zs.rs: "Mesa's draws there carry 0x01000700 (DISABLE_ZS)": a clear
    // or a draw into a target with no depth or stencil attachment.
    let none =
        ZsInput { is_clear: true, depth_test: true, depth_write: true, stencil_test: true, ..Default::default() };
    assert_eq!(zs_word(none, 1), 0x0100_0700);
    assert_eq!(zs_word(ZsInput { is_clear: false, ..none }, 1), 0x0100_0700);

    // pe_zs.rs: the word before the fix, "0x00040711 (D24S8, ALWAYS, no
    // write, no DISABLE_ZS)": what a colour clear gives with an attachment.
    let attached =
        ZsInput { is_clear: true, has_depth_attachment: true, has_stencil_attachment: true, ..Default::default() };
    let rest = h("VIVS_PE_DEPTH_CONFIG_DEPTH_MODE_Z")
        | h("VIVS_PE_DEPTH_CONFIG_DEPTH_FORMAT_D24S8")
        | h("VIVS_PE_DEPTH_CONFIG_UNK18");
    assert_eq!(zs_word(attached, 1) | rest, 0x0004_0711);
    // A depth clear adds WRITE_ENABLE and nothing else.
    assert_eq!(zs_word(ZsInput { clear_depth: true, ..attached }, 1) | rest, 0x0004_0711 | w);

    // A draw with the test and the write on carries the GL function.
    let draw = ZsInput { depth_test: true, depth_write: true, has_depth_attachment: true, ..Default::default() };
    assert_eq!(zs_word(draw, 1), field("VIVS_PE_DEPTH_CONFIG_DEPTH_FUNC", 1) | w);
    // A draw with nothing on, with an attachment: DISABLE_ZS, ALWAYS.
    assert_eq!(zs_word(ZsInput { has_depth_attachment: true, ..Default::default() }, 1), d | f);
}

// --- pe_overwrite.rs -------------------------------------------------------

#[test]
fn pe_overwrite_fields_fit_the_header() {
    // pe_overwrite.rs: "PE_COLOR_FORMAT.COMPONENTS, 4 bits", and the per-RT
    // PE_HALTI5_RT_COLORMASK one.
    assert_eq!(field_max("VIVS_PE_COLOR_FORMAT_COMPONENTS"), 0xf);
    assert_eq!(field_max("VIVS_PE_HALTI5_RT_COLORMASK_COMPONENTS"), 0xf);
    let ow = h("VIVS_PE_COLOR_FORMAT_OVERWRITE");
    let ow_rt = h("VIVS_PE_HALTI5_RT_COLORMASK_OVERWRITE");
    assert_eq!(ow & h("VIVS_PE_COLOR_FORMAT_COMPONENTS__MASK"), 0);
    assert_eq!(ow_rt & h("VIVS_PE_HALTI5_RT_COLORMASK_COMPONENTS__MASK"), 0);
    assert_eq!((ow.count_ones(), ow_rt.count_ones()), (1, 1));
    assert_eq!(h_at("VIVS_PE_HALTI5_RT_COLORMASK", 1) - h_at("VIVS_PE_HALTI5_RT_COLORMASK", 0), 4);

    let word = |c: yakogl::vivante::pe_overwrite::PeColor| {
        field("VIVS_PE_COLOR_FORMAT_COMPONENTS", c.components) | if c.overwrite { ow } else { 0 }
    };
    let word_rt = |c: yakogl::vivante::pe_overwrite::PeColor| {
        field("VIVS_PE_HALTI5_RT_COLORMASK_COMPONENTS", c.components) | if c.overwrite { ow_rt } else { 0 }
    };

    // Every answer fits the field: placing it loses no bit.
    for mask in 0..=0x1f {
        for blend in [false, true] {
            for alpha in [0, 8] {
                for target in [PeTarget::Window, PeTarget::Fbo] {
                    for msaa in [false, true] {
                        let c = pe_color(mask, blend, alpha, target, msaa);
                        assert_eq!(c.components & !field_max("VIVS_PE_COLOR_FORMAT_COMPONENTS"), 0);
                        let placed = word(c) & h("VIVS_PE_COLOR_FORMAT_COMPONENTS__MASK");
                        assert_eq!(placed >> h("VIVS_PE_COLOR_FORMAT_COMPONENTS__SHIFT"), c.components);
                    }
                }
            }
        }
    }

    // RGBA target, full mask, no blend: all four components and OVERWRITE.
    let full = pe_color(0xf, false, 8, PeTarget::Fbo, false);
    assert_eq!(word(full), h("VIVS_PE_COLOR_FORMAT_COMPONENTS__MASK") | ow);
    assert_eq!(word_rt(full), h("VIVS_PE_HALTI5_RT_COLORMASK_COMPONENTS__MASK") | ow_rt);
    // The X8R8G8B8 window: a full RGB mask is a full mask (u_format.h:751).
    assert_eq!(word(pe_color(0x7, false, 0, PeTarget::Window, false)), word(full));
    // Blending or MSAA drops OVERWRITE and keeps the mask.
    assert_eq!(word(pe_color(0xf, true, 8, PeTarget::Fbo, false)), h("VIVS_PE_COLOR_FORMAT_COMPONENTS__MASK"));
    assert_eq!(word(pe_color(0xf, false, 8, PeTarget::Fbo, true)), h("VIVS_PE_COLOR_FORMAT_COMPONENTS__MASK"));
    // A GL_RGB FBO texture: R, G and B only, never OVERWRITE.
    assert_eq!(word(pe_color(0xf, false, 0, PeTarget::Fbo, false)), field("VIVS_PE_COLOR_FORMAT_COMPONENTS", 0x7));
}
