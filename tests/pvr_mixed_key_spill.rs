// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! PowerVR: colour outputs of mixed classes (signed integer, unsigned
//! integer and float targets in one draw, as dEQP `fragment_out.random`
//! seeds declare them) that run past the four output registers spill to
//! tile buffers and come back at the end-of-tile reload with every value
//! intact (plan #349 item mixkey-spill-test; docs/notes/pvr-int-mixed-targets.md,
//! the tile-buffer spill family).
//!
//! Each case's per-target list (`chain::compile_fragment_targets`, draw
//! buffer i written from location i) is compiled, the fragment program is
//! run once per pixel of a tile in the usc_exec host model, the end-of-tile
//! program `mrt_layout::layout` names runs over the tile, and each emit's
//! bytes are compared with the constant the shader wrote to that output:
//! integers as they are, R32F as its float bits, RGBA16F as two halves a
//! dword. The lines below the helpers are the same harness as
//! tests/pvr_fragout_f16_spill.rs (tests/usc_exec is the model's own).
//!
//! HOST-ONLY: no GPU runs.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_mixed_key_spill
//! ```
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]

use yakogl::pvr::mrt_layout::{layout, Place};
use yakogl::shaderc::online::powervr::chain::{compile_fragment_targets, TargetPack};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{ShcIntRt, SHC_RT_F16X4, SHC_RT_F32};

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
    assert!(rec.num_outputs <= REGS as u8, "{what}: at most the four output registers: {}", rec.num_outputs);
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
        runs.push(PixelRun { stores });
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

/// The kinds of target a mix is made of.
#[derive(Clone, Copy)]
enum K {
    /// R32I
    I1,
    /// RG32I
    I2,
    /// RGBA32I
    I4,
    /// R32UI
    U1,
    /// RG32UI
    U2,
    /// RGBA32UI
    U4,
    /// R32F
    F1,
    /// RGBA16F
    H4,
}

impl K {
    fn target(self) -> TargetPack {
        let int = |channels, signed| TargetPack::Int(ShcIntRt { channels, bits: 32, signed });
        match self {
            K::I1 => int(1, true),
            K::I2 => int(2, true),
            K::I4 => int(4, true),
            K::U1 => int(1, false),
            K::U2 => int(2, false),
            K::U4 => int(4, false),
            K::F1 => TargetPack::Class(SHC_RT_F32),
            K::H4 => TargetPack::Class(SHC_RT_F16X4),
        }
    }

    fn dwords(self) -> u8 {
        match self {
            K::I1 | K::U1 | K::F1 => 1,
            K::I2 | K::U2 | K::H4 => 2,
            K::I4 | K::U4 => 4,
        }
    }

    fn ty(self) -> &'static str {
        match self {
            K::I1 => "int",
            K::I2 => "ivec2",
            K::I4 => "ivec4",
            K::U1 => "uint",
            K::U2 => "uvec2",
            K::U4 => "uvec4",
            K::F1 => "float",
            K::H4 => "vec4",
        }
    }

    /// The dwords output k is given: distinct per output, component and
    /// kind, every float exact (R32F) or exact as a half (RGBA16F).
    fn value(self, k: usize) -> Vec<u32> {
        let k32 = k as u32;
        let n = usize::from(self.dwords());
        match self {
            K::I1 | K::I2 | K::I4 => (0..n as u32).map(|c| 0xdead_0000u32 ^ (0x1111 * (k32 + 1)) ^ (c << 20)).collect(),
            K::U1 | K::U2 | K::U4 => (0..n as u32).map(|c| 0xc0de_0000 | ((k32 + 1) << 8) | c).collect(),
            K::F1 => vec![(-(k as f32) - 1.5).to_bits()],
            K::H4 => {
                let v = [k as f32 + 0.5, -(k as f32 + 1.0), 0.25 * k as f32, 2.0 + k as f32];
                let h = |x: f32| u32::from(usc_exec::f32_to_f16(x));
                vec![h(v[0]) | h(v[1]) << 16, h(v[2]) | h(v[3]) << 16]
            }
        }
    }

    /// The GLSL constant of [`K::value`].
    fn glsl(self, k: usize) -> String {
        let v = self.value(k);
        let ty = self.ty();
        match self {
            K::I1 | K::I2 | K::I4 => {
                format!("{ty}({})", v.iter().map(|x| (*x as i32).to_string()).collect::<Vec<_>>().join(", "))
            }
            K::U1 | K::U2 | K::U4 => {
                format!("{ty}({})", v.iter().map(|x| format!("{x}u")).collect::<Vec<_>>().join(", "))
            }
            K::F1 => format!("float({:?})", -(k as f32) - 1.5),
            K::H4 => {
                let x = [k as f32 + 0.5, -(k as f32 + 1.0), 0.25 * k as f32, 2.0 + k as f32];
                format!("vec4({})", x.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(", "))
            }
        }
    }
}

use K::*;

/// Mixes of signed, unsigned and float targets: the first outputs fill the
/// registers, the later ones spill (what `fragment_out.random` seeds with
/// three or four attachments of mixed type reach), with the end-of-tile
/// program each takes.
fn mixes() -> Vec<(&'static str, Vec<K>, &'static str)> {
    vec![
        ("int, uint, float: the float spills", vec![I1, U2, F1], "eot3_tb"),
        ("uvec4, int, float: two spill", vec![U4, I1, F1], "eot3_tb12"),
        ("float, ivec2, uvec4, uint: two spill", vec![F1, I2, U4, U1], "eot4_tb2"),
        ("uint, int, float, vec4 half: one spills, even start", vec![U1, I1, F1, H4], "eot4_tb"),
        ("uvec2, ivec2, ivec4, float: two spill", vec![U2, I2, I4, F1], "eot4_tb2"),
        ("half vec4, int, uint, float: the float spills", vec![H4, I1, U1, F1], "eot4_tb"),
        ("ivec4, uvec4, float: two spill", vec![I4, U4, F1], "eot3_tb12"),
        ("int, uvec4, ivec2, half vec4: three spill", vec![I1, U4, I2, H4], "eot4_tb3"),
    ]
}

/// Every attachment of every mix ends, at every pixel of the tile, with the
/// dwords its output was given, whatever its class and whether it stayed in
/// the registers or took the tile-buffer store and reload.
#[test]
fn each_mixed_class_attachment_ends_with_its_value() {
    for (what, kinds, program) in mixes() {
        let targets: Vec<TargetPack> = kinds.iter().map(|k| k.target()).collect();
        let dwords: Vec<u8> = kinds.iter().map(|k| k.dwords()).collect();
        let l = layout(&dwords).unwrap();
        assert_eq!(l.program.name(), program, "{what}: the end-of-tile program");
        assert!(l.place[..kinds.len()].iter().any(|p| matches!(p, Place::TileBuffer { .. })), "{what}: spills");

        let mut src = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\n");
        for (k, c) in kinds.iter().enumerate() {
            src += &format!("layout(location = {k}) out highp {} out{k};\n", c.ty());
        }
        src += "void main() {\n";
        for (k, c) in kinds.iter().enumerate() {
            src += &format!("  out{k} = {};\n", c.glsl(k));
        }
        src += "}\n";

        let rec = compile(&src, &targets);
        let (picture, runs) = run_tile(what, &rec, &dwords, |_| usc_exec::sentinel_inputs(1.0e30));
        for (k, at) in picture.iter().enumerate() {
            for (p, got) in at.iter().enumerate() {
                assert_eq!(
                    *got,
                    kinds[k].value(k),
                    "{what}: output {k} ({:?}) at pixel {}: {got:x?}",
                    l.place[k],
                    PIXELS[p]
                );
            }
        }
        /* each spilled dword is stored exactly once a pixel */
        let spilled: usize = (0..kinds.len())
            .filter(|&i| matches!(l.place[i], Place::TileBuffer { .. }))
            .map(|i| usize::from(dwords[i]))
            .sum();
        assert!(runs.iter().all(|r| r.stores.len() == spilled), "{what}: {spilled} tile stores a pixel");
    }
}
