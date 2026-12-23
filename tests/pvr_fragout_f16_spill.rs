// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: the tile-buffer store of the third and later colour outputs and
//! the end-of-tile reload of them, both run through the host byte model
//! (tests/usc_exec), so the bytes each attachment ends with are checked end
//! to end (plan #400 item pvr-tb-model, Fail family F1: the 96 AM62P
//! `fragment_out.array.{int,uint,float}` cases of 2- and 4-dword formats and
//! 18 `fragment_out.random` seeds, "Image comparison failed";
//! docs/notes/pvr-fragout-array-float.md section 5 step 1,
//! docs/notes/pvr-int-mixed-targets.md).
//!
//! For each target list the online compiler's fragment program
//! (`chain::compile_fragment_targets`) runs once per pixel of a tile: the
//! targets that fit stay in the pixel output registers, the rest go through
//! the mask (`savmsk.vm`/`.icm`, `pck.cov`, the shift, `tstz`, `csel`) and
//! `st.tiled` to tile buffer k at the pixel's `TILED_ST_COMP_c`. Then the
//! end-of-tile program `mrt_layout::layout` names -- pco's captured words
//! from driver/src/pvr_usc_eot_blob.h, patched with each buffer's address
//! at the byte offsets `eot_tb_upload` (driver/src/pvr_render.c) uses --
//! runs over the tile: `emitpix` of the register targets, then per spilled
//! target the `add64_32` of `TILED_LD_COMP0`, the `ld.regbl` of 1024 dwords
//! into the tile's pixel outputs, the `wdf` and its `emitpix`. Each emit's
//! pixel outputs at the PBE source position `mrt_layout` gives
//! (`Place::source_pos`, the one the back end packs) are the attachment's
//! bytes, checked against the values the shader wrote.
//!
//! The tile layout (pixel p's register r at `4p + r`, its `TILED_ST_COMP_c`
//! = `4 (4p + c)`, `TILED_LD_COMP0` = 0) is the model's stand-in for the
//! hardware's (`usc_exec::EotTile`): the host cannot see that one, and pco's
//! store and reload pair relies on it agreeing. What is checked is the rest:
//! which buffer each spilled target is stored to and reloaded from, which
//! dword lands where, that the reload follows the register emits it
//! overwrites, the waits, the single-sampled mask, and that the driver's
//! patch offsets are the program's address immediates.
//!
//! HOST-ONLY: no GPU runs. The board side (what the USC and PBE do with
//! the same words) is item pvr-tb-probe's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_fragout_f16_spill
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use std::collections::BTreeMap;

use yakogl::pvr::mrt_layout::{layout, Place};
use yakogl::shaderc::online::powervr::chain::{compile_fragment_targets, TargetPack};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{ShcIntRt, SHC_RT_F16X4};

mod usc_exec;

/* ---- the end-of-tile programs, as the driver uploads them -------------------- */

const BLOB: &str = include_str!("../driver/src/pvr_usc_eot_blob.h");

/// A `#define NAME value` of the blob header.
fn define(name: &str) -> u32 {
    let line = BLOB.lines().find(|l| l.starts_with(&format!("#define {name} "))).expect(name);
    let v = line.split_whitespace().nth(2).unwrap().trim_end_matches('u');
    v.strip_prefix("0x").map(|h| u32::from_str_radix(h, 16)).unwrap_or_else(|| v.parse()).unwrap()
}

/// The words of `pvr_usc_<program>_words`, with the sentinel immediates
/// `PVR_USC_EOT_TB_ADDR_LO/HI` as their values.
fn program_words(program: &str) -> Vec<u32> {
    let head = format!("uint32_t pvr_usc_{program}_words[] = {{");
    let at = BLOB.find(&head).unwrap_or_else(|| panic!("{program} in the blob header"));
    let body = &BLOB[at + head.len()..];
    let body = &body[..body.find("};").unwrap()];
    body.split(',')
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| match t {
            "PVR_USC_EOT_TB_ADDR_LO" => define("PVR_USC_EOT_TB_ADDR_LO"),
            "PVR_USC_EOT_TB_ADDR_HI" => define("PVR_USC_EOT_TB_ADDR_HI"),
            h => u32::from_str_radix(h.trim_start_matches("0x").trim_end_matches('u'), 16).unwrap(),
        })
        .collect()
}

/// The byte offsets `eot_tb_upload` patches in `program`, one (lo, hi) per
/// spilled emit, from the rows of `pvr_usc_eot_tb_n_addr_bytes` and
/// `pvr_usc_eot4_tb_k_addr_bytes` the header names by comment.
fn addr_bytes(program: &str) -> Vec<(usize, usize)> {
    let tag = format!("/* {program} */");
    let line = BLOB.lines().find(|l| l.trim_end().ends_with(&tag)).unwrap_or_else(|| panic!("{tag} row"));
    let n: Vec<usize> =
        line.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).map(|t| t.parse().unwrap()).collect();
    /* the trailing comment holds the program's digits: three pairs first */
    n[..6].chunks(2).map(|p| (p[0], p[1])).filter(|p| *p != (0, 0)).collect()
}

/// `program` as `eot_tb_upload` leaves it: tile buffer k's address patched
/// in at its byte offsets.
fn uploaded(program: &str, buffers: &[u64]) -> Vec<u8> {
    let mut bytes: Vec<u8> = program_words(program).iter().flat_map(|w| w.to_le_bytes()).collect();
    let at = addr_bytes(program);
    assert_eq!(at.len(), buffers.len(), "{program}: one patched pair per spilled emit");
    for (&(lo, hi), &tb) in at.iter().zip(buffers) {
        bytes[lo..lo + 4].copy_from_slice(&(tb as u32).to_le_bytes());
        bytes[hi..hi + 4].copy_from_slice(&((tb >> 32) as u32).to_le_bytes());
    }
    bytes
}

/// The temporaries a program names (sources and destinations).
fn temps_named(image: &[u8]) -> u32 {
    const TEMP: u32 = 1;
    let mut off = 0usize;
    let mut n = 0;
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        let s = [g.lower.as_ref().map(srcs), g.upper.as_ref().map(srcs)].into_iter().flatten().flatten();
        let d = g.dst.as_ref().map(dsts).into_iter().flatten();
        for o in s.chain(d).flatten() {
            if o.bank == TEMP {
                n = n.max(o.index + 1);
            }
        }
        off += g.total;
    }
    n
}

/// The operation names of `image`, group by group.
fn op_names(image: &[u8]) -> Vec<&'static str> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        out.extend(g.instrs().map(|(_, ph, r)| ops_for(r, ph).next().map(|o| o.name).unwrap_or("?")));
        off += g.total;
    }
    out
}

/* ---- the fragment program ------------------------------------------------------ */

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Rec {
    num_outputs: u8,
    num_tile_buffers: u8,
    tile_buffer_sh: u16,
    image: Vec<u8>,
}

/// `src` through the chain for the per-target list `targets` (draw buffer i
/// written from location i), as the back end asks for a framebuffer's list.
fn compile(src: &str, targets: &[TargetPack]) -> Rec {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("front end: {}", e.msg));
        let rec = compile_fragment_targets(&l.module, &l.reflection, a, targets)
            .unwrap_or_else(|e| panic!("{targets:?}: chain: {e:?}"));
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Rec {
            num_outputs: rec.num_outputs,
            num_tile_buffers: rec.num_tile_buffers,
            tile_buffer_sh: rec.tile_buffer_sh,
            image: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    })
    .unwrap()
}

/* ---- one tile, end to end -------------------------------------------------------- */

/// Tile buffer k's address: 32 KiB apart, as the driver allocates them
/// (`TILE_BUFFER_ALLOC_BYTES`) and the GL host tests' `p_query` answers.
fn tile_buffer(k: usize) -> u64 {
    0x80_3E00_0000 + 0x8000 * k as u64
}

/// Output registers a pixel has (CR_USC_PIXEL_OUTPUT_CTRL width 4,
/// src/pvr/backend.rs) and dwords a spilled emit reloads
/// (`PVR_USC_EOT_TB_DWORDS`: 16 x 16 pixels x 4).
const REGS: u32 = 4;
const TILE_PIXELS: u32 = 256;

/// What a dword of the model's memory or pixel outputs holds before anything
/// wrote it: distinct per place, so a dword read from the wrong one shows.
fn poison(tag: u32, i: u32) -> u32 {
    0xdead_0000 ^ (tag << 12) ^ i
}

/// The pixels of the tile the cases run, by position in the 16x16 tile:
/// the first, its neighbour, one a row down and the last.
const PIXELS: [u32; 4] = [0, 1, 17, 255];

/// The PBE state pair the end-of-tile PDS puts in shared registers 2i, 2i+1
/// for emit i: markers here, so each emit's pair shows.
fn state_of(i: usize) -> [u32; 2] {
    [0x5e00_0000 | (2 * i as u32), 0x5e00_0000 | (2 * i as u32 + 1)]
}

/// A target's dwords at each pixel of [`PIXELS`], as the PBE gets them.
type Picture = Vec<Vec<Vec<u32>>>;

/// What the fragment program of `rec` left for one pixel.
struct PixelRun {
    regs: BTreeMap<u32, u32>,
    stores: Vec<(u64, u32, u32)>,
}

/// Runs `rec` at every pixel of [`PIXELS`] (the inputs `inputs(p)` give,
/// single sampled, the record's tile-buffer pairs uploaded as the back end
/// does: buffer k's address at `tile_buffer_sh + 2k`), then the end-of-tile
/// program of the layout of `dwords` over the tile; the bytes each target
/// is emitted with at each pixel, and the per-pixel runs.
fn run_tile(
    what: &str,
    rec: &Rec,
    dwords: &[u8],
    inputs: impl Fn(u32) -> usc_exec::Inputs,
) -> (Picture, Vec<PixelRun>) {
    let l = layout(dwords).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let n = usize::from(l.targets);
    let spilled = l.place[..n].iter().filter(|p| matches!(p, Place::TileBuffer { .. })).count();
    assert_eq!(usize::from(rec.num_tile_buffers), spilled, "{what}: one tile buffer per spilled target");
    assert_eq!(rec.num_outputs, REGS as u8, "{what}: the four output registers");
    let buffers: Vec<u64> = (0..spilled).map(tile_buffer).collect();

    /* the fragment program, pixel by pixel */
    let mut mem: Vec<(u64, Vec<u32>)> = buffers
        .iter()
        .enumerate()
        .map(|(k, &b)| (b, (0..REGS * TILE_PIXELS).map(|i| poison(k as u32 + 1, i)).collect()))
        .collect();
    let mut pixout: Vec<u32> = (0..REGS * TILE_PIXELS).map(|i| poison(0xf, i)).collect();
    let mut runs = Vec::new();
    for &p in &PIXELS {
        let mut inp = inputs(p);
        let sh = usize::from(rec.tile_buffer_sh);
        for (k, &b) in buffers.iter().enumerate() {
            inp.shared[sh + 2 * k] = b as u32;
            inp.shared[sh + 2 * k + 1] = (b >> 32) as u32;
        }
        inp.samples = 1;
        inp.savmsk = 1;
        usc_exec::set_tile_store(usc_exec::TileStore { comp: usc_exec::tiled_st_comp_of(p, REGS), icm: 0 });
        usc_exec::take_tile_stores();
        let regs = usc_exec::run_binary(&rec.image, &inp, true);
        usc_exec::set_tile_store(usc_exec::TILE_STORE_DEFAULT);
        let regs = regs.unwrap_or_else(|e| panic!("{what}: fragment program at pixel {p}: {e}"));
        let stores = usc_exec::take_tile_stores();
        for (&r, &v) in &regs {
            if r < REGS {
                pixout[(REGS * p + r) as usize] = v;
            }
        }
        for &(addr, data, mask) in &stores {
            assert_eq!(mask & 1, 1, "{what}: pixel {p}: the store's mask covers the single sample: {mask:#x}");
            let (b, words) = mem
                .iter_mut()
                .find(|(b, w)| addr >= *b && addr < *b + 4 * w.len() as u64)
                .unwrap_or_else(|| panic!("{what}: pixel {p}: a store to {addr:#x}, in no tile buffer"));
            words[((addr - *b) / 4) as usize] = data;
        }
        runs.push(PixelRun { regs, stores });
    }

    /* the end-of-tile program over the tile */
    let program = l.program.name();
    let eot = uploaded(program, &buffers);
    assert!(
        temps_named(&eot) <= define("PVR_USC_EOT_TB_TEMPS"),
        "{what}: {program} fits the temporaries its DOUTU gives"
    );
    let mut inp = usc_exec::sentinel_inputs(1.0e30);
    for i in 0..n {
        inp.shared[2 * i..2 * i + 2].copy_from_slice(&state_of(i));
    }
    inp.mem = mem;
    usc_exec::set_eot_tile(pixout);
    usc_exec::run_binary(&eot, &inp, true).unwrap_or_else(|e| panic!("{what}: {program}: {e}"));
    let emits = usc_exec::take_emits();
    assert_eq!(emits.len(), n, "{what}: {program} emits every target");
    let mut picture = Vec::new();
    for (i, e) in emits.iter().enumerate() {
        assert_eq!(e.state, state_of(i), "{what}: emit {i} reads its own PBE state pair");
        let pos = u32::from(l.place[i].source_pos());
        let d = u32::from(dwords[i]);
        picture
            .push(PIXELS.iter().map(|&p| (0..d).map(|c| e.pixout[(REGS * p + pos + c) as usize]).collect()).collect());
    }
    (picture, runs)
}

/* ---- the cases ----------------------------------------------------------------- */

const RGBA16F: TargetPack = TargetPack::Class(SHC_RT_F16X4);
const fn uint(channels: u8, bits: u8) -> TargetPack {
    TargetPack::Int(ShcIntRt { channels, bits, signed: false })
}
const RG32UI: TargetPack = uint(2, 32);
const RGBA32UI: TargetPack = uint(4, 32);

fn half(x: f32) -> u32 {
    u32::from(usc_exec::f32_to_f16(x))
}

/// Element k of a float case: four components, every one exact as a half.
fn float_elem(k: usize) -> [f32; 4] {
    let k = k as f32;
    [k + 0.5, -(k + 1.0), 0.25 * k, 2.0 + k]
}

/// Element k of an integer case: distinct per element and component.
fn uint_elem(k: usize) -> [u32; 4] {
    let k = k as u32;
    [0x1000 * k + 1, 0xdead_0000 + k, 0x0bad_0000 | k << 4, 0xffff_fff0 - k]
}

/// dEQP's array shape, `layout(location = 0) out highp <ty> out0[n]`,
/// element k a constant.
fn const_array(ty: &str, n: usize, elem: impl Fn(usize) -> String) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
    s += &format!("layout(location = 0) out highp {ty} out0[{n}];\nvoid main() {{\n");
    for k in 0..n {
        s += &format!("  out0[{k}] = {ty}({});\n", elem(k));
    }
    s + "}\n"
}

/// The packed dwords of float element k on an RGBA16F target: two halves a
/// dword, the first component in the low half.
fn float_dwords(k: usize) -> Vec<u32> {
    let v = float_elem(k);
    vec![half(v[0]) | half(v[1]) << 16, half(v[2]) | half(v[3]) << 16]
}

/// One case: the target list, its dwords per target, the shader, the
/// expected dwords of element k.
struct Case {
    what: &'static str,
    targets: Vec<TargetPack>,
    dwords: Vec<u8>,
    program: &'static str,
    src: String,
    want: Box<dyn Fn(usize) -> Vec<u32>>,
}

fn rgba16f(n: usize, program: &'static str, what: &'static str) -> Case {
    let src = const_array("vec4", n, |k| float_elem(k).iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(", "));
    Case { what, targets: vec![RGBA16F; n], dwords: vec![2; n], program, src, want: Box::new(float_dwords) }
}

fn uints(n: usize, comps: usize, program: &'static str, what: &'static str) -> Case {
    let ty = if comps == 2 { "uvec2" } else { "uvec4" };
    let src =
        const_array(ty, n, |k| uint_elem(k)[..comps].iter().map(|x| format!("{x}u")).collect::<Vec<_>>().join(", "));
    let target = if comps == 2 { RG32UI } else { RGBA32UI };
    Case {
        what,
        targets: vec![target; n],
        dwords: vec![comps as u8; n],
        program,
        src,
        want: Box::new(move |k| uint_elem(k)[..comps].to_vec()),
    }
}

/// The F1 shapes (dEQP's three attachments) and the four-attachment ones
/// (two, then three spilled), with the modf and mat4 precision shapes of
/// the shader executor beside them.
fn cases() -> Vec<Case> {
    vec![
        rgba16f(3, "eot3_tb", "array.float.rgba16f_highp_vec4 (3 x RGBA16F)"),
        uints(3, 2, "eot3_tb", "array.uint.rg32ui_highp_uvec2 (3 x RG32UI)"),
        uints(3, 4, "eot3_tb12", "array.uint.rgba32ui_highp_uvec4 (3 x RGBA32UI)"),
        rgba16f(4, "eot4_tb2", "4 x RGBA16F highp vec4"),
        uints(4, 2, "eot4_tb2", "4 x RG32UI uvec2"),
        uints(4, 4, "eot4_tb3", "4 x RGBA32UI (precision mat4)"),
        uints(2, 4, "eot2_tb1", "2 x RGBA32UI (common.modf vec4)"),
    ]
}

/// Every attachment of every case ends, at every pixel of the tile, with
/// the dwords its element was given: the registers' targets from their
/// registers, the spilled ones stored to their own tile buffer and reloaded
/// by the end-of-tile program the layout names, before their emit.
#[test]
fn each_attachment_ends_with_its_elements_bytes() {
    for c in cases() {
        let l = layout(&c.dwords).unwrap();
        assert_eq!(l.program.name(), c.program, "{}: the end-of-tile program", c.what);
        let rec = compile(&c.src, &c.targets);
        let (picture, runs) = run_tile(c.what, &rec, &c.dwords, |_| usc_exec::sentinel_inputs(1.0e30));
        for (k, at) in picture.iter().enumerate() {
            for (p, got) in at.iter().enumerate() {
                assert_eq!(
                    *got,
                    (c.want)(k),
                    "{}: attachment {k} ({:?}) at pixel {}: {got:x?}",
                    c.what,
                    l.place[k],
                    PIXELS[p]
                );
            }
        }
        /* each spilled dword stored exactly once a pixel */
        let spilled: usize = (0..c.dwords.len())
            .filter(|&i| matches!(l.place[i], Place::TileBuffer { .. }))
            .map(|i| usize::from(c.dwords[i]))
            .sum();
        assert!(runs.iter().all(|r| r.stores.len() == spilled), "{}: {spilled} tile stores a pixel", c.what);
    }
}

/// dEQP's shapes with varyings, different at every pixel: each pixel's
/// attachments are its own values, so the reload puts each pixel's spilled
/// dwords back at that pixel. Float elements from smooth varyings, integer
/// ones from flat varyings, as es3fFragmentOutputTests.cpp declares them.
#[test]
fn each_pixel_gets_its_own_spilled_values() {
    for (what, ty, target, n, d, flat) in [
        ("4 x RGBA16F from varyings", "vec4", RGBA16F, 4usize, 2u8, false),
        ("3 x RG32UI from flat varyings", "uvec2", RG32UI, 3, 2, true),
        ("4 x RGBA32UI from flat varyings", "uvec4", RGBA32UI, 4, 4, true),
    ] {
        let mut src = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
        let q = if flat { "flat in highp" } else { "in highp" };
        for k in 0..n {
            src += &format!("{q} {ty} var0_{k};\n");
        }
        src += &format!("layout(location = 0) out highp {ty} out0[{n}];\nvoid main() {{\n");
        for k in 0..n {
            src += &format!("  out0[{k}] = var0_{k};\n");
        }
        src += "}\n";
        let rec = compile(&src, &vec![target; n]);
        let dwords = vec![d; n];
        /* coefficient i at the j-th pixel: i + 256j as a float (exact as a
         * half), or as an integer with the pixel's position in the high half */
        let inputs = |p: u32| {
            let j = PIXELS.iter().position(|&q| q == p).unwrap() as u32;
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            inp.coeff =
                (0..256u32).map(|i| if flat { p << 16 | i } else { ((i + 256 * j) as f32).to_bits() }).collect();
            inp
        };
        let (picture, runs) = run_tile(what, &rec, &dwords, inputs);
        let l = layout(&dwords).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for (k, at) in picture.iter().enumerate() {
            for (pi, got) in at.iter().enumerate() {
                /* what this pixel's run left for target k: its registers or
                 * its stores to buffer k at the pixel's offsets */
                let want: Vec<u32> = match l.place[k] {
                    Place::Register { first } => {
                        (0..u32::from(d)).map(|c| runs[pi].regs[&(u32::from(first) + c)]).collect()
                    }
                    Place::TileBuffer { index } => {
                        let comp = usc_exec::tiled_st_comp_of(PIXELS[pi], REGS);
                        (0..usize::from(d))
                            .map(|c| {
                                let at = tile_buffer(usize::from(index)) + u64::from(comp[c]);
                                runs[pi].stores.iter().find(|s| s.0 == at).map(|s| s.1).unwrap_or_else(|| {
                                    panic!("{what}: pixel {}: no store of target {k} dword {c}", PIXELS[pi])
                                })
                            })
                            .collect()
                    }
                };
                assert_eq!(*got, want, "{what}: attachment {k} at pixel {}", PIXELS[pi]);
                assert!(
                    seen.insert(got.clone()),
                    "{what}: attachment {k} at pixel {}: {got:x?} not distinct",
                    PIXELS[pi]
                );
            }
        }
    }
}

/// The driver patches each spilled emit's buffer address into the
/// immediates the program's `add64_32` reads before its `ld.regbl`, in emit
/// order (`pvr_usc_eot_*_addr_bytes`), and every program of the table has
/// the reload's shape: per spilled emit two immediate moves, `add64_32`
/// of `TILED_LD_COMP0`, the idx0 move, `ld.regbl`, `wdf`, `emitpix`.
#[test]
fn driver_patch_offsets_are_the_programs_address_immediates() {
    for (program, spills) in
        [("eot2_tb1", 1), ("eot3_tb", 1), ("eot3_tb12", 2), ("eot4_tb", 1), ("eot4_tb2", 2), ("eot4_tb3", 3)]
    {
        let at = addr_bytes(program);
        assert_eq!(at.len(), spills, "{program}");
        let words = program_words(program);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        /* each patched pair holds a sentinel as captured, and the k-th is
         * the k-th pair of immediate moves of the program */
        let mut imms = Vec::new();
        let mut off = 0usize;
        while off < bytes.len() {
            let g = decode_group(&bytes, off).unwrap();
            if let Some((_, _, r)) = g.instrs().next() {
                if let Some(v) = r.get("imm32") {
                    let pos = (off..off + g.total - 3)
                        .find(|&b| u32::from_le_bytes(bytes[b..b + 4].try_into().unwrap()) == v)
                        .expect("the immediate's bytes");
                    imms.push(pos);
                }
            }
            off += g.total;
        }
        let pairs: Vec<(usize, usize)> = imms.chunks(2).map(|p| (p[0], p[1])).collect();
        assert_eq!(pairs, at, "{program}: the driver's offsets are the program's immediates, in emit order");
        let names = op_names(&bytes);
        assert_eq!(names.iter().filter(|n| **n == "ld.regbl").count(), spills, "{program}: {names:?}");
        assert_eq!(names.iter().filter(|n| **n == "emitpix").count(), program.as_bytes()[3] as usize - b'0' as usize);
    }
}
