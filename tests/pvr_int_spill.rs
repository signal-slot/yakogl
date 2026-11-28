// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! Integer colour outputs past the PowerVR pixel's four output registers,
//! stored to tile buffers (issue #313, the family "PowerVR: integer
//! attachments past four output registers need a tile-buffer spill"; item
//! fix-int-spill).
//!
//! A BXS-4-64 pixel has four 32-bit output registers. The colour targets
//! take them in draw-buffer order (`pvr::mrt_layout::layout`); the first
//! target that does not fit and every one after it are stored by the
//! fragment program to tile buffers 0, 1, 2, and the end-of-tile program
//! loads each back before emitting it. The end-of-tile programs are Mesa
//! 26.2.1's, captured (`tools/pco_shc/usc_blobs.txt`); the two this item
//! wires are `eot2_tb1` (`eot 2 1`: two targets, the second spilled) and
//! `eot3_tb12` (`eot 3 1 2`: three targets, the last two spilled).
//!
//! What is checked, per shape, on the host:
//!
//! - the online compiler builds the program of the draw's key (one integer
//!   layout's own key, or the mixed key of the list) with the layout of
//!   `mrt_layout::layout`: the registers it spans (`num_outputs`), the
//!   targets it stores (`num_tile_buffers`), the pixel output registers it
//!   writes, and each `st.tiled` store traced to the tile buffer's address
//!   pair (`tile_buffer_sh + 2 * buffer`) and the dword's offset register
//!   (`tiled_st_comp`);
//! - the back end's acceptance rule (`pvr::backend::int_targets_drawn`)
//!   draws the list with that program and with no other;
//! - the end-of-tile program of the layout is the captured one.
//!
//! The shapes: two RGBA32UI (dEQP `common.modf` vec3/vec4, the shader
//! executor's `out0` and `out1`); three RGBA32UI
//! (`fragment_out.array.uint.rgba32ui`); the `fragment_out.random` lists 11,
//! 18, 31, 53, 89 and 92; and the shader executor's matrix outputs of the
//! `precision.{matrixcompmult,outerproduct,transpose}` mat4, mat4x2 and
//! mat4x3 cases, which write one unsigned vector per column to four colour
//! attachments. The matrix shapes compile with their spill, but their draw
//! needs a fourth draw buffer beside an integer one, which the back end
//! still refuses by name (RC14, not this item's): the test pins both.
//!
//! HOST-ONLY: no GPU runs and no pixel is read back. The end-of-tile emit
//! of these layouts through the GL core is tests/es3_pvr_int_mixed_gl.rs's
//! and tests/pvr_eot_words_pin.rs's.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_int_spill
//! ```
#![cfg(all(feature = "host-test", feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::backend::*;
use yakogl::pvr::backend::{int_targets_drawn, surf_out_dwords};
use yakogl::pvr::mrt_layout::{layout, EotProgram, MrtLayout, Place};
use yakogl::pvr::target_keys::{draw_mixed_key, REFUSE_MIX_TARGETS, REFUSE_NOT_A_MIX, REFUSE_ONE_LAYOUT_PAST_FOUR};
use yakogl::shaderc::online::powervr::assemble::tiled_st_comp;
use yakogl::shaderc::online::powervr::chain::compile_fragment_for;
use yakogl::shaderc::online::powervr::decode::{decode_group, Group};
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::{dsts, srcs, Operand};
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::ShcShader;
use yakogl::target_key::gles_surf_target_key;

/* `regbank` (isa_tables.rs ENUMS) */
const SPECIAL: u32 = 0;
const TEMP: u32 = 1;
const SHARED: u32 = 4;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the chain recorded for one fragment shader.
#[derive(Debug)]
struct Rec {
    blend_key: u32,
    num_outputs: u8,
    num_tile_buffers: u8,
    tile_buffer_sh: u16,
    image: Vec<u8>,
}

/// One fragment shader through the chain under the variant `key`, or the
/// refusal.
fn compile_for(src: &str, key: u32) -> Result<Rec, String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).map_err(|e| format!("front end: {}", e.msg))?;
        let rec = compile_fragment_for(&l.module, &l.reflection, a, key).map_err(|e| format!("chain: {e:?}"))?;
        // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
        let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
        Ok(Rec {
            blend_key: rec.blend_key,
            num_outputs: rec.num_outputs,
            num_tile_buffers: rec.num_tile_buffers,
            tile_buffer_sh: rec.tile_buffer_sh,
            image: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
        })
    })
    .unwrap()
}

/// The program's groups, in order.
fn groups(image: &[u8]) -> Vec<Group> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        off += g.total;
        out.push(g);
    }
    out
}

/// The operation names of a group.
fn names(g: &Group) -> Vec<&'static str> {
    g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next().map(|o| o.name)).collect()
}

/// A group's sources, s0..s5.
fn group_srcs(g: &Group) -> [Option<Operand>; 6] {
    let mut out = [None; 6];
    for r in [g.lower.as_ref(), g.upper.as_ref()].into_iter().flatten() {
        for (o, s) in out.iter_mut().zip(srcs(r)) {
            if s.is_some() {
                *o = s;
            }
        }
    }
    out
}

fn group_dsts(g: &Group) -> [Option<Operand>; 2] {
    g.dst.as_ref().map(dsts).unwrap_or([None; 2])
}

/// The pixel output registers written, in order.
fn pixout_writes(image: &[u8]) -> Vec<u32> {
    groups(image)
        .iter()
        .filter(|g| names(g) == ["mbyp"])
        .filter_map(|g| {
            let d = group_dsts(g)[0]?;
            (d.bank == SPECIAL && (32..36).contains(&d.index)).then(|| d.index - 32)
        })
        .collect()
}

/// The program's tile-buffer stores, in order, as (the shared register of
/// the buffer's address pair, the `tiled_st_comp` offset register): each
/// `st.tiled` traced back to the `add64_32` that made its address from the
/// pair's low dword and the pixel's offset, as tests/es3_pvr_mrt4.rs traces
/// them. A `wdf` drains each store, and a `nop` ends the program.
fn tile_stores(image: &[u8]) -> Vec<(u32, u32)> {
    let gs = groups(image);
    let mut out = Vec::new();
    for (i, g) in gs.iter().enumerate() {
        if names(g) != ["st.tiled"] {
            continue;
        }
        let s = group_srcs(g);
        let (data, addr) = (s[0].expect("data in s0"), s[3].expect("address in s3"));
        assert_eq!(data.bank, TEMP, "a stored dword comes from a temporary");
        assert_eq!(names(&gs[i + 1]), ["wdf"], "a wdf drains each store");
        let add = gs[..i]
            .iter()
            .rev()
            .find(|g| names(g) == ["add64_32"] && group_dsts(g)[0] == Some(addr))
            .expect("the address's add64_32");
        let a = group_srcs(add);
        let (lo, off) = (a[0].unwrap(), a[2].unwrap());
        assert_eq!((lo.bank, off.bank), (SHARED, SPECIAL));
        out.push((lo.index, off.index));
    }
    if !out.is_empty() {
        assert_eq!(gs.last().map(names), Some(vec!["nop"]), "a nop ends a program whose last group is a store's wdf");
    }
    out
}

/// The GLSL output type of an integer surface format: `ivecN` or `uvecN` by
/// its channels (`int`/`uint` for one).
fn glsl_type(fmt: u8) -> String {
    let l = gles_surf_int_layout(fmt).unwrap_or_else(|| panic!("format {fmt} is not integer"));
    match (l.signed, l.channels) {
        (true, 1) => "int".into(),
        (false, 1) => "uint".into(),
        (true, n) => format!("ivec{n}"),
        (false, n) => format!("uvec{n}"),
    }
}

/// A fragment shader writing one output per format of `fmts`, at locations
/// 0.., from a flat varying.
fn shader(fmts: &[u8]) -> String {
    let mut s = String::from("#version 300 es\nprecision highp float;\nprecision highp int;\nflat in highp ivec4 v;\n");
    for (i, &f) in fmts.iter().enumerate() {
        s += &format!("layout(location = {i}) out highp {} o{i};\n", glsl_type(f));
    }
    s += "void main() {\n";
    for (i, &f) in fmts.iter().enumerate() {
        let ch = gles_surf_int_layout(f).unwrap().channels;
        let swz = &"xyzw"[..usize::from(ch)];
        s += &format!("  o{i} = {}(v.{swz} + {i});\n", glsl_type(f));
    }
    s + "}\n"
}

/// The draw of attachments `fmts` (the frame's own is attachment 0) with
/// the program `fs`.
fn draw(fmts: &[u8], fs: &ShcShader) -> GlesDraw {
    let mut d = GlesDraw::ZERO;
    d.target_gpu = 0x1000;
    d.target_format = fmts[0];
    d.num_targets = fmts.len() as u8;
    for (i, &f) in fmts.iter().enumerate() {
        d.targets[i] = GlesDrawTarget { gpu: 0x1000 * (i as u64 + 1), w: 64, h: 64, format: f, out_shift: 0 };
    }
    d.index_count = 3;
    d.color_write = true;
    d.color_mask = 0xf;
    d.fs = fs;
    d
}

/// The key the GL core gives a draw into `fmts`: the mixed key of the list,
/// or the one integer layout's own.
fn key_of(fmts: &[u8]) -> u32 {
    let d = draw(fmts, &ShcShader::ZERO);
    match draw_mixed_key(&d) {
        Ok(k) => k,
        Err(_) => {
            assert!(fmts.iter().all(|&f| f == fmts[0]), "{fmts:?}: not a mix, so one layout");
            gles_surf_target_key(fmts[0]).expect("a key")
        }
    }
}

fn mrt(fmts: &[u8]) -> MrtLayout {
    let d: Vec<u8> = fmts.iter().map(|&f| surf_out_dwords(f) as u8).collect();
    layout(&d).unwrap_or_else(|e| panic!("{fmts:?}: {e:?}"))
}

/// The program of `fmts`' key has the layout `mrt_layout::layout` gives the
/// list: its registers, its tile buffers, the register writes of the
/// targets that stay in registers, and one store per dword of every spilled
/// target to that target's buffer. The record it comes back with.
fn compiled_as_laid_out(name: &str, fmts: &[u8]) -> Rec {
    let l = mrt(fmts);
    let key = key_of(fmts);
    let rec = compile_for(&shader(fmts), key).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert_eq!(rec.blend_key, key, "{name}: the record keeps its key");
    assert_eq!((rec.num_outputs, rec.num_tile_buffers), (l.output_regs, l.tile_buffers), "{name}: registers, buffers");
    let (mut regs, mut stores) = (Vec::new(), Vec::new());
    for (i, &f) in fmts.iter().enumerate() {
        let dw = surf_out_dwords(f);
        match l.place[i] {
            Place::Register { first } => regs.extend((0..dw).map(|k| u32::from(first) + k)),
            Place::TileBuffer { index } => {
                stores.extend((0..dw).map(|k| {
                    (u32::from(rec.tile_buffer_sh) + 2 * u32::from(index), u32::from(tiled_st_comp(k as u16)))
                }))
            }
        }
    }
    assert_eq!(pixout_writes(&rec.image), regs, "{name}: the register targets' dwords, in order");
    assert_eq!(tile_stores(&rec.image), stores, "{name}: (buffer's address pair, dword offset) per stored dword");
    rec
}

fn record(rec: &Rec) -> ShcShader {
    ShcShader {
        blend_key: rec.blend_key,
        num_outputs: rec.num_outputs,
        num_tile_buffers: rec.num_tile_buffers,
        tile_buffer_sh: rec.tile_buffer_sh,
        ..ShcShader::ZERO
    }
}

/// The back end draws `fmts` with the program `rec`, and not with one that
/// stores a different number of targets or spans other registers.
fn drawn_only_with(name: &str, fmts: &[u8], rec: &Rec) {
    let fs = record(rec);
    assert_eq!(int_targets_drawn(&draw(fmts, &fs), Some(&fs)), Ok(()), "{name}");
    assert_eq!(int_targets_drawn(&draw(fmts, &fs), None), Err(REFUSE_NOT_A_MIX), "{name}: no program");
    let fewer = ShcShader { num_tile_buffers: fs.num_tile_buffers - 1, ..fs };
    assert_eq!(int_targets_drawn(&draw(fmts, &fewer), Some(&fewer)), Err(REFUSE_NOT_A_MIX), "{name}: fewer stores");
    let wider = ShcShader { num_outputs: fs.num_outputs + 1, ..fs };
    assert_eq!(int_targets_drawn(&draw(fmts, &wider), Some(&wider)), Err(REFUSE_NOT_A_MIX), "{name}: other registers");
}

/// dEQP `common.modf` vec3/vec4: the executor's two RGBA32UI attachments,
/// eight dwords. Output 0 at r0-r3, output 1's four dwords in tile buffer
/// 0, under the layout's own key; the two-target program reads it back.
#[test]
fn two_rgba32ui_targets_spill_the_second() {
    let fmts = [GLES_SURF_RGBA32UI; 2];
    let l = mrt(&fmts);
    assert_eq!(l.place[..2], [Place::Register { first: 0 }, Place::TileBuffer { index: 0 }]);
    assert_eq!((l.program, l.program.name()), (EotProgram::Eot2Tb, "eot2_tb1"));
    let rec = compiled_as_laid_out("2 x RGBA32UI", &fmts);
    assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 1));
    assert_eq!(pixout_writes(&rec.image), [0, 1, 2, 3]);
    assert_eq!(tile_stores(&rec.image).len(), 4, "output 1's four dwords");
    drawn_only_with("2 x RGBA32UI", &fmts, &rec);
    /* under a colour mask the key is another one, which the compiler still
     * refuses by name: a masked target reads the pixel's registers, and a
     * spilled target is not in them */
    let masked = key_of(&fmts) | yakogl::shaderc::shc_blend_key_mask_off(1);
    let e = compile_for(&shader(&fmts), masked).expect_err("a masked spill is refused");
    assert!(e.contains("integer colour outputs past the pixel's four output registers"), "{e}");
}

/// dEQP `fragment_out.array.uint.rgba32ui` (and `.int.rgba32i`): three
/// attachments of four dwords. Output 0 at r0-r3, outputs 1 and 2 in tile
/// buffers 0 and 1; the three-target program reads both back.
#[test]
fn three_rgba32_targets_spill_the_last_two() {
    for f in [GLES_SURF_RGBA32UI, GLES_SURF_RGBA32I] {
        let fmts = [f; 3];
        let l = mrt(&fmts);
        assert_eq!(l.place[1..3], [Place::TileBuffer { index: 0 }, Place::TileBuffer { index: 1 }]);
        assert_eq!((l.program, l.program.name()), (EotProgram::Eot3Tb2, "eot3_tb12"));
        let name = gles_surf_name(f);
        let rec = compiled_as_laid_out(name, &fmts);
        assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 2), "{name}");
        assert_eq!(tile_stores(&rec.image).len(), 8, "{name}: two outputs' dwords");
        drawn_only_with(name, &fmts, &rec);
    }
}

/// The `fragment_out.random` lists of two and three attachments that pass
/// the four registers with a spill this item's programs emit: the second of
/// two (`eot2_tb1`) and the last two of three (`eot3_tb12`). Each compiles
/// under its mixed key as laid out and is drawn with that program.
#[test]
fn fragment_out_random_lists_spill_under_their_mixed_key() {
    let lists: &[(u32, &[u8], EotProgram)] = &[
        (11, &[GLES_SURF_RG32I, GLES_SURF_RGBA32I], EotProgram::Eot2Tb),
        (18, &[GLES_SURF_R32UI, GLES_SURF_RGBA32I], EotProgram::Eot2Tb),
        (31, &[GLES_SURF_RG8UI, GLES_SURF_RGBA32UI, GLES_SURF_RG32I], EotProgram::Eot3Tb2),
        (53, &[GLES_SURF_RG8I, GLES_SURF_RGBA32UI], EotProgram::Eot2Tb),
        (89, &[GLES_SURF_R32UI, GLES_SURF_RGBA32UI, GLES_SURF_RG16UI], EotProgram::Eot3Tb2),
        (92, &[GLES_SURF_RGBA16I, GLES_SURF_RGBA32I], EotProgram::Eot2Tb),
    ];
    for &(case, fmts, program) in lists {
        let name = format!("random.{case}");
        assert_eq!(mrt(fmts).program, program, "{name}");
        assert!(draw_mixed_key(&draw(fmts, &ShcShader::ZERO)).is_ok(), "{name}: a mix");
        let rec = compiled_as_laid_out(&name, fmts);
        drawn_only_with(&name, fmts, &rec);
    }
}

/// dEQP's fragment shader executor for a matrix result of `cols` columns
/// and `rows` rows (`glsShaderExecUtil.cpp`, the `precision.*` cases of
/// `matrixCompMult`, `outerProduct` and `transpose`): the matrix is written
/// as one `uvec<rows>` per column, `floatBitsToUint` of it, to locations
/// 0..cols.
fn matrix_executor(cols: usize, rows: usize, expr: &str, decls: &str) -> String {
    let mut s = format!("#version 300 es\nprecision highp float;\nprecision highp int;\n{decls}");
    for c in 0..cols {
        s += &format!("layout(location = {c}) out highp uvec{rows} o_out0_{c};\n");
    }
    let ty = if cols == rows { format!("mat{cols}") } else { format!("mat{cols}x{rows}") };
    s += &format!("void main (void)\n{{\n\thighp {ty} out0 = {expr};\n");
    for c in 0..cols {
        s += &format!("\to_out0_{c} = floatBitsToUint(out0[{c}]);\n");
    }
    s + "}\n"
}

/// The executor's mat4, mat4x2 and mat4x3 results: four columns, so four
/// colour attachments of one 32-bit unsigned layout (RG32UI for two rows,
/// RGBA32UI for three and four). The program of the layout's key compiles
/// with the columns past the four registers stored to tile buffers, as
/// `mrt_layout::layout` lays the four targets out (`eot4_tb2`, `eot4_tb3`).
/// The draw is still refused by name: a fourth draw buffer of one integer
/// layout past the four registers (RC14's fourth draw buffer is not this
/// item's), so these cases do not pass yet.
#[test]
fn matrix_executor_shapes_compile_with_their_spill() {
    /// One executor result: the matrix's columns and rows, the attachments'
    /// format, the expression and its uniforms, and the layout of the four
    /// columns: the end-of-tile program, the registers and the tile buffers.
    struct Case {
        name: &'static str,
        cols: usize,
        rows: usize,
        fmt: u8,
        expr: &'static str,
        decls: &'static str,
        program: EotProgram,
        regs: u8,
        buffers: u8,
    }
    let cases = [
        Case {
            name: "matrixcompmult mat4",
            cols: 4,
            rows: 4,
            fmt: GLES_SURF_RGBA32UI,
            expr: "matrixCompMult(a, b)",
            decls: "uniform highp mat4 a;\nuniform highp mat4 b;\n",
            program: EotProgram::Eot4Tb { spilled: 3 },
            regs: 4,
            buffers: 3,
        },
        Case {
            name: "outerproduct mat4x2",
            cols: 4,
            rows: 2,
            fmt: GLES_SURF_RG32UI,
            expr: "outerProduct(r, c)",
            decls: "uniform highp vec2 r;\nuniform highp vec4 c;\n",
            program: EotProgram::Eot4Tb { spilled: 2 },
            regs: 4,
            buffers: 2,
        },
        Case {
            name: "transpose mat4x3",
            cols: 4,
            rows: 3,
            fmt: GLES_SURF_RGBA32UI,
            expr: "transpose(m)",
            decls: "uniform highp mat3x4 m;\n",
            program: EotProgram::Eot4Tb { spilled: 3 },
            regs: 4,
            buffers: 3,
        },
    ];
    for Case { name, cols, rows, fmt, expr, decls, program, regs, buffers } in cases {
        let fmts = [fmt; 4];
        let l = mrt(&fmts);
        assert_eq!((l.program, l.output_regs, l.tile_buffers), (program, regs, buffers), "{name}");
        let key = gles_surf_target_key(fmt).expect("a key");
        let rec = compile_for(&matrix_executor(cols, rows, expr, decls), key).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(rec.blend_key, key, "{name}");
        assert_eq!((rec.num_outputs, rec.num_tile_buffers), (regs, buffers), "{name}");
        let dw = surf_out_dwords(fmt);
        let in_regs = 4 - u32::from(buffers);
        assert_eq!(pixout_writes(&rec.image), (0..dw * in_regs).collect::<Vec<_>>(), "{name}: register columns");
        let want: Vec<(u32, u32)> = (0..u32::from(buffers))
            .flat_map(|b| (0..dw).map(move |k| (b, k)))
            .map(|(b, k)| (u32::from(rec.tile_buffer_sh) + 2 * b, u32::from(tiled_st_comp(k as u16))))
            .collect();
        assert_eq!(tile_stores(&rec.image), want, "{name}: the spilled columns' dwords");
        /* the draw: four attachments of one integer layout, refused by name */
        let fs = record(&rec);
        assert_eq!(int_targets_drawn(&draw(&fmts, &fs), Some(&fs)), Err(REFUSE_ONE_LAYOUT_PAST_FOUR), "{name}");
    }
    /* and a fourth draw buffer in a mix is refused by the key */
    let mix = [GLES_SURF_RGBA32UI, GLES_SURF_R32UI, GLES_SURF_R32UI, GLES_SURF_R32UI];
    let fs = ShcShader::ZERO;
    assert_eq!(int_targets_drawn(&draw(&mix, &fs), Some(&fs)), Err(REFUSE_MIX_TARGETS));
}
