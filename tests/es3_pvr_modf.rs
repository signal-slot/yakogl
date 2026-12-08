// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! GLSL ES 3.00 `modf(x, out i)` in a fragment shader on the PowerVR online
//! back end: the shape of dEQP-GLES3's `builtin_functions.common.modf.*_fragment`
//! cases. The front end lowers modf to `i = trunc(x)` and `x - trunc(x)`
//! (`lower.rs` `modf`), so the fraction keeps the sign of `x`; dEQP's shader
//! executor then writes both results, as `floatBitsToUint`, to two integer
//! attachments of one layout (`o_out0` at location 0, `o_out1` at 1: R32UI
//! for `float`, RG32UI for `vec2`, RGBA32UI for `vec3` and `vec4`). The
//! integer render target variant (`shc_blend_key_int_rt`) packs each output
//! for the key's layout, output `n` into the pixel's dwords from `n * d`, `d`
//! the layout's dword count, the registers `src/pvr/backend.rs` emits
//! attachment `n` from. Two RGBA32UI outputs take eight dwords, past the
//! pixel's four output registers: the program is then built per target
//! (`chain::build_fragment_with`), output 0 in the four registers and output
//! 1 stored to tile buffer 0, which the two-target end-of-tile program
//! `eot2_tb1` loads back (issue #313; refused by name until that program
//! was captured).
//!
//! The `*_vertex` cases run modf in the vertex shader, pass both results as
//! flat varyings and draw them through a passthrough fragment shader into the
//! same two integer attachments. The back end refused every draw into an
//! integer attachment beside another one; it now draws attachments of one
//! integer layout with the program that packs them all
//! (`int_targets_drawn`), which is the executor's draw for both
//! stages, and attachments of two integer layouts with the program of
//! their mixed key (`target_key::shc_blend_key_mixed`). Two RGBA32UI
//! attachments (`vec3` and `vec4`) are drawn with the program that spills
//! the second.
//!
//! The sources follow dEQP's `glsShaderExecUtil.cpp` fragment executor and
//! `es3fShaderCommonFunctionTests.cpp` (VK-GL-CTS, Apache-2.0, Copyright (c)
//! 2014 The Android Open Source Project and The Khronos Group Inc.).
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test es3_pvr_modf
//!
//! gate: test host-test,gpu-powervr,shaderc-online
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::backend::{GlesDraw, GlesDrawTarget, GLES_SURF_R32UI, GLES_SURF_RG32UI, GLES_SURF_RGBA32UI};
use yakogl::pvr::backend::int_targets_drawn;
use yakogl::pvr::target_keys::REFUSE_NOT_A_MIX;
use yakogl::shaderc::online::powervr::chain::{compile_fragment_for, compile_vertex};
use yakogl::shaderc::online::powervr::decode::decode_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::dsts;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{shc_blend_key_int_rt, shc_blend_key_mask_off, ShcIntRt, ShcShader};
use yakogl::target_key::shc_blend_key_mixed;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// What the chain recorded for one fragment shader.
#[derive(Debug)]
struct Rec {
    num_outputs: u8,
    num_tile_buffers: u8,
    blend_key: u32,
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
            num_outputs: rec.num_outputs,
            num_tile_buffers: rec.num_tile_buffers,
            blend_key: rec.blend_key,
            image: code.iter().flat_map(|w| w.to_le_bytes()).collect(),
        })
    })
    .unwrap()
}

/// The program's operations, in order: (name, the first destination's bank
/// and index).
fn ops(image: &[u8]) -> Vec<(&'static str, Option<(u32, u32)>)> {
    let mut off = 0usize;
    let mut out = Vec::new();
    while off < image.len() {
        let g = decode_group(image, off).expect("decodes");
        for (_, ph, r) in g.instrs() {
            let Some(op) = ops_for(r, ph).next() else { continue };
            let d0 = g.dst.as_ref().and_then(|d| dsts(d)[0]).map(|o| (o.bank, o.index));
            out.push((op.name, d0));
        }
        off += g.total;
    }
    out
}

/// The pixel output registers a program writes, in order: the destinations
/// of the moves into the bank the last operation writes (the program ends
/// on its last pixel output write).
fn pixel_outputs(image: &[u8]) -> Vec<u32> {
    let ops = ops(image);
    let (_, Some((bank, _))) = *ops.last().expect("a program") else { panic!("ends without a destination") };
    ops.iter().filter_map(|(_, d)| d.filter(|(b, _)| *b == bank).map(|(_, i)| i)).collect()
}

/// dEQP's fragment executor for `modf` of `ty` at `prec`: the input from a
/// varying, both results written as their bits to integer outputs 0 and 1.
fn modf_fragment(ty: &str, prec: &str) -> String {
    let uty = match ty {
        "float" => "uint",
        "vec2" => "uvec2",
        "vec3" => "uvec3",
        _ => "uvec4",
    };
    format!(
        "#version 300 es\n\
         in {prec} {ty} vtx_out_in0;\n\
         layout(location = 0) out highp {uty} o_out0;\n\
         layout(location = 1) out highp {uty} o_out1;\n\
         void main (void)\n{{\n\
         \t{prec} {ty} in0 = vtx_out_in0;\n\
         \t{prec} {ty} out0;\n\
         \t{prec} {ty} out1;\n\
         \tout0 = modf(in0, out1);\n\
         \to_out0 = floatBitsToUint(out0);\n\
         \to_out1 = floatBitsToUint(out1);\n\
         }}\n"
    )
}

/// The integer variant of a 32-bit unsigned target of `channels` channels.
fn u32_key(channels: u8) -> u32 {
    shc_blend_key_int_rt(ShcIntRt { channels, bits: 32, signed: false })
}

/// `float` and `vec2` at every precision: both outputs packed one after the
/// other, two R32UI dwords or two RG32UI pairs, and the record says so.
#[test]
fn modf_float_and_vec2_write_both_outputs() {
    for prec in ["lowp", "mediump", "highp"] {
        for (ty, channels) in [("float", 1u8), ("vec2", 2)] {
            let key = u32_key(channels);
            let rec = compile_for(&modf_fragment(ty, prec), key).unwrap_or_else(|e| panic!("{ty} {prec}: {e}"));
            let n = 2 * channels;
            assert_eq!(rec.num_outputs, n, "{ty} {prec}: the two outputs' dwords");
            assert_eq!(rec.blend_key, key, "{ty} {prec}: the variant's key in the record");
            let outs = pixel_outputs(&rec.image);
            assert_eq!(outs.len(), usize::from(n), "{ty} {prec}: one write a dword: {outs:?}");
            let first = outs[0];
            assert_eq!(outs, (first..first + u32::from(n)).collect::<Vec<_>>(), "{ty} {prec}: consecutive dwords");
        }
    }
}

/// The whole part is `trunc(x)` and the fraction `x - trunc(x)`, so the
/// fraction keeps the sign of `x`: the modf program is, to the byte, the
/// program that writes those two expressions, through the trunc the PowerVR
/// already selects (pco's `bcsel(x < 0, ceil(x), floor(x))`).
#[test]
fn modf_is_trunc_and_the_difference() {
    for prec in ["lowp", "mediump", "highp"] {
        for (ty, channels) in [("float", 1u8), ("vec2", 2)] {
            let key = u32_key(channels);
            let modf = compile_for(&modf_fragment(ty, prec), key).expect("modf compiles");
            let spelled =
                modf_fragment(ty, prec).replace("out0 = modf(in0, out1);", "out1 = trunc(in0); out0 = in0 - out1;");
            let spelled = compile_for(&spelled, key).expect("trunc and subtract compile");
            assert_eq!(modf.image, spelled.image, "{ty} {prec}");
        }
    }
}

/// Output 1's dwords follow output 0's: two R32UI outputs are, to the byte,
/// one RG32UI output of both values, and two RG32UI outputs one RGBA32UI
/// output -- the registers the back end emits attachment 1 from.
#[test]
fn second_output_follows_the_first() {
    let fs =
        |decls: &str, body: &str| format!("#version 300 es\nflat in highp uvec4 a;\n{decls}void main() {{ {body} }}\n");
    let pairs = [
        (
            fs(
                "layout(location = 0) out highp uint o0;\nlayout(location = 1) out highp uint o1;\n",
                "o0 = a.x; o1 = a.y;",
            ),
            fs("layout(location = 0) out highp uvec2 o;\n", "o = a.xy;"),
            1u8,
        ),
        (
            fs(
                "layout(location = 0) out highp uvec2 o0;\nlayout(location = 1) out highp uvec2 o1;\n",
                "o0 = a.xy; o1 = a.zw;",
            ),
            fs("layout(location = 0) out highp uvec4 o;\n", "o = a;"),
            2,
        ),
    ];
    for (two, one, channels) in pairs {
        let two = compile_for(&two, u32_key(channels)).expect("two outputs compile");
        let one = compile_for(&one, u32_key(2 * channels)).expect("one output compiles");
        assert_eq!(one.num_outputs, two.num_outputs, "{channels}");
        assert_eq!(one.image, two.image, "{channels}");
    }
}

/// The dwords a program stores to tile buffers (`st.tiled`, one a dword).
fn tile_stores(image: &[u8]) -> usize {
    ops(image).iter().filter(|(name, _)| *name == "st.tiled").count()
}

/// Two RGBA32UI outputs take eight dwords, and the pixel has four output
/// registers: `vec3` and `vec4` at every precision write output 0 to the
/// four registers and store output 1's four dwords to tile buffer 0, never
/// past the registers. The record says so (four registers, one tile buffer,
/// the layout's key), which is what the back end draws two RGBA32UI
/// attachments with. They were refused by name ("integer colour outputs
/// past the pixel's four output registers") until `eot2_tb1` was captured.
#[test]
fn modf_vec3_and_vec4_spill_the_second_output() {
    for prec in ["lowp", "mediump", "highp"] {
        for ty in ["vec3", "vec4"] {
            let key = u32_key(4);
            let rec = compile_for(&modf_fragment(ty, prec), key).unwrap_or_else(|e| panic!("{ty} {prec}: {e}"));
            assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 1), "{ty} {prec}: r0-r3 and tile buffer 0");
            assert_eq!(rec.blend_key, key, "{ty} {prec}: the variant's key in the record");
            assert_eq!(tile_stores(&rec.image), 4, "{ty} {prec}: output 1's four dwords");
            let (last, dst) = *ops(&rec.image).last().expect("a program");
            assert_eq!((last, dst), ("nop", None), "{ty} {prec}: the stores' nop ends the program");
            let fs = record(&rec);
            assert_eq!(int_targets_drawn(&executor_draw(GLES_SURF_RGBA32UI, 2, &fs), Some(&fs)), Ok(()), "{ty} {prec}");
        }
    }
    /* float and vec2 fit the registers: their programs store nothing */
    for (ty, channels) in [("float", 1u8), ("vec2", 2)] {
        let rec = compile_for(&modf_fragment(ty, "highp"), u32_key(channels)).expect("compiles");
        assert_eq!((rec.num_tile_buffers, tile_stores(&rec.image)), (0, 0), "{ty}");
    }
}

/// One output under the integer key is what it was: its packed dwords
/// alone, and the same program whether or not a second shader with two
/// outputs was compiled in between.
#[test]
fn one_integer_output_is_unchanged() {
    let one = "#version 300 es\nprecision highp float;\nin highp float v;\nlayout(location = 0) out highp uint o;\n\
               void main() { float w; o = floatBitsToUint(modf(v, w) + w); }\n";
    let a = compile_for(one, u32_key(1)).expect("compiles");
    assert_eq!(a.num_outputs, 1);
    assert_eq!(pixel_outputs(&a.image).len(), 1);
    compile_for(&modf_fragment("vec2", "highp"), u32_key(2)).expect("compiles");
    let b = compile_for(one, u32_key(1)).expect("compiles");
    assert_eq!(a.image, b.image);
}

/// Outputs at locations that leave a gap, or a key whose layout packs
/// narrower channels into a shared dword: the first refused by name, the
/// second packed per output (16-bit pairs, one dword an output).
#[test]
fn gaps_are_refused_and_narrow_layouts_pack_per_output() {
    let gap = "#version 300 es\nin highp float v;\nlayout(location = 0) out highp uint a;\n\
               layout(location = 2) out highp uint b;\nvoid main() { a = floatBitsToUint(v); b = 1u; }\n";
    let e = compile_for(gap, u32_key(1)).expect_err("refused");
    assert!(e.contains("other than colour outputs 0.."), "{e}");
    let rg16 = shc_blend_key_int_rt(ShcIntRt { channels: 2, bits: 16, signed: false });
    let two = "#version 300 es\nin highp vec2 v;\nlayout(location = 0) out highp uvec2 a;\n\
               layout(location = 1) out highp uvec2 b;\nvoid main() { a = floatBitsToUint(v); b = floatBitsToUint(v.yx); }\n";
    let rec = compile_for(two, rg16).expect("compiles");
    assert_eq!(rec.num_outputs, 2);
    assert_eq!(pixel_outputs(&rec.image).len(), 2);
}

/// dEQP's vertex executor for `modf` of `ty` at `prec`: the input an
/// attribute, both results written to flat varyings
/// (`glsShaderExecUtil.cpp` `generateVertexShader`).
fn modf_vertex(ty: &str, prec: &str) -> String {
    format!(
        "#version 300 es\n\
         in highp vec4 a_position;\n\
         in {prec} {ty} a_in0;\n\
         flat out {prec} {ty} vtx_out_out0;\n\
         flat out {prec} {ty} vtx_out_out1;\n\
         void main (void)\n{{\n\
         \tgl_Position = a_position;\n\
         \tgl_PointSize = 1.0;\n\
         \t{prec} {ty} in0 = a_in0;\n\
         \t{prec} {ty} out0;\n\
         \t{prec} {ty} out1;\n\
         \tout0 = modf(in0, out1);\n\
         \tvtx_out_out0 = out0;\n\
         \tvtx_out_out1 = out1;\n\
         }}\n"
    )
}

/// The passthrough fragment shader of dEQP's vertex executor
/// (`generatePassthroughFragmentShader`): the two flat varyings written as
/// their bits to integer outputs 0 and 1.
fn passthrough_fragment(ty: &str, prec: &str) -> String {
    let uty = match ty {
        "float" => "uint",
        "vec2" => "uvec2",
        "vec3" => "uvec3",
        _ => "uvec4",
    };
    format!(
        "#version 300 es\n\
         flat in {prec} {ty} vtx_out_out0;\n\
         flat in {prec} {ty} vtx_out_out1;\n\
         layout(location = 0) out highp {uty} o_out0;\n\
         layout(location = 1) out highp {uty} o_out1;\n\
         void main (void)\n{{\n\
         \to_out0 = floatBitsToUint(vtx_out_out0);\n\
         \to_out1 = floatBitsToUint(vtx_out_out1);\n\
         }}\n"
    )
}

/// One vertex shader through the chain, or the refusal.
fn compile_vs(src: &str) -> Result<(), String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Vertex, text).map_err(|e| format!("front end: {}", e.msg))?;
        compile_vertex(&l.module, &l.reflection, a).map_err(|e| format!("chain: {e:?}"))?;
        Ok(())
    })
    .unwrap()
}

/// The draw dEQP's executor makes: points into `n` attachments of
/// `format` (the frame's own is attachment 0), with the program `fs`.
fn executor_draw(format: u8, n: u8, fs: &ShcShader) -> GlesDraw {
    let t = GlesDrawTarget { gpu: 0x10_0000, w: 64, h: 1, format, out_shift: 0 };
    let mut d = GlesDraw { target_gpu: t.gpu, target_w: 64, target_h: 1, target_format: format, ..GlesDraw::ZERO };
    for (i, target) in d.targets[..usize::from(n)].iter_mut().enumerate() {
        *target = GlesDrawTarget { gpu: t.gpu + 0x1_0000 * i as u64, ..t };
    }
    d.num_targets = n;
    d.fs = fs;
    d
}

/// The program record the back end reads at a draw: the variant's key, the
/// dwords it writes and the tile buffers it stores to.
fn record(rec: &Rec) -> ShcShader {
    ShcShader {
        blend_key: rec.blend_key,
        num_outputs: rec.num_outputs,
        num_tile_buffers: rec.num_tile_buffers,
        ..ShcShader::ZERO
    }
}

/// The `*_vertex` cases: modf in the vertex shader compiles at every type
/// and precision, and for `float` and `vec2` the passthrough fragment
/// shader under the integer variant writes both attachments' dwords: the
/// program the back end now draws two R32UI (RG32UI) attachments with.
/// Before, the back end refused every such draw ("an integer colour
/// attachment beside another colour attachment"), for the vertex and the
/// fragment cases alike.
#[test]
fn modf_vertex_executor_is_drawn_for_float_and_vec2() {
    for prec in ["lowp", "mediump", "highp"] {
        for ty in ["float", "vec2", "vec3", "vec4"] {
            compile_vs(&modf_vertex(ty, prec)).unwrap_or_else(|e| panic!("{ty} {prec} vertex: {e}"));
        }
        for (ty, channels, format) in [("float", 1u8, GLES_SURF_R32UI), ("vec2", 2, GLES_SURF_RG32UI)] {
            let rec = compile_for(&passthrough_fragment(ty, prec), u32_key(channels))
                .unwrap_or_else(|e| panic!("{ty} {prec} passthrough: {e}"));
            assert_eq!(rec.num_outputs, 2 * channels, "{ty} {prec}");
            let fs = record(&rec);
            assert!(int_targets_drawn(&executor_draw(format, 2, &fs), Some(&fs)).is_ok(), "{ty} {prec}: drawn");
        }
    }
}

/// `vec3` and `vec4`: two RGBA32UI attachments take eight output registers,
/// the pixel has four. The passthrough writes attachment 0 to the registers
/// and stores attachment 1 to tile buffer 0, and the back end draws the two
/// attachments with exactly that program: one that claims eight registers,
/// or stores nothing, is refused.
#[test]
fn modf_vertex_vec3_and_vec4_are_drawn_with_the_spilling_program() {
    for prec in ["lowp", "mediump", "highp"] {
        for ty in ["vec3", "vec4"] {
            let rec = compile_for(&passthrough_fragment(ty, prec), u32_key(4))
                .unwrap_or_else(|e| panic!("{ty} {prec} passthrough: {e}"));
            assert_eq!((rec.num_outputs, rec.num_tile_buffers), (4, 1), "{ty} {prec}");
            assert_eq!(tile_stores(&rec.image), 4, "{ty} {prec}");
            let fs = record(&rec);
            let d = executor_draw(GLES_SURF_RGBA32UI, 2, &fs);
            assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()), "{ty} {prec}: drawn");
        }
    }
    let d = |fs: &ShcShader| int_targets_drawn(&executor_draw(GLES_SURF_RGBA32UI, 2, fs), Some(fs));
    let ok = ShcShader { blend_key: u32_key(4), num_outputs: 4, num_tile_buffers: 1, ..ShcShader::ZERO };
    assert_eq!(d(&ok), Ok(()));
    let eight = ShcShader { num_outputs: 8, num_tile_buffers: 0, ..ok };
    assert_eq!(d(&eight), Err(REFUSE_NOT_A_MIX), "eight registers");
    let no_store = ShcShader { num_tile_buffers: 0, ..ok };
    assert_eq!(d(&no_store), Err(REFUSE_NOT_A_MIX), "attachment 1 from a tile buffer nothing stored to");
    let one_target = ShcShader { num_outputs: 4, num_tile_buffers: 0, ..ok };
    assert_eq!(d(&one_target), Err(REFUSE_NOT_A_MIX), "one RGBA32UI target's program");
}

/// What the back end still refuses beside an integer attachment: two
/// layouts under one layout's program, an attachment slot with no image, a
/// program keyed for another layout or under a colour mask, one that writes
/// fewer dwords than the attachments take, no program, a clear, and RGBA8
/// beside R32UI under R32UI's program (a mix needs its mixed key).
#[test]
fn several_int_targets_are_drawn_only_with_their_program() {
    let rec = compile_for(&passthrough_fragment("float", "highp"), u32_key(1)).expect("compiles");
    let fs = record(&rec);
    let ok = executor_draw(GLES_SURF_R32UI, 2, &fs);
    assert!(int_targets_drawn(&ok, Some(&fs)).is_ok());

    let mut other = ok;
    other.targets[1].format = GLES_SURF_RG32UI;
    assert!(int_targets_drawn(&other, Some(&fs)).is_err(), "two layouts");
    let mut none = ok;
    none.targets[1].gpu = 0;
    assert!(int_targets_drawn(&none, Some(&fs)).is_err(), "a GL_NONE slot");
    let wrong_key = ShcShader { blend_key: u32_key(2), ..fs };
    assert!(int_targets_drawn(&ok, Some(&wrong_key)).is_err(), "another layout's variant");
    let masked = ShcShader { blend_key: fs.blend_key | shc_blend_key_mask_off(1), ..fs };
    assert!(int_targets_drawn(&ok, Some(&masked)).is_err(), "a colour mask");
    let one = ShcShader { num_outputs: 1, ..fs };
    assert!(int_targets_drawn(&ok, Some(&one)).is_err(), "attachment 1 from registers nothing wrote");
    assert!(int_targets_drawn(&ok, None).is_err(), "no program");
    let clear = GlesDraw { do_clear: true, ..ok };
    assert!(int_targets_drawn(&clear, Some(&fs)).is_err(), "a clear");
    let quad = GlesDraw { clear_quad: true, ..ok };
    assert!(int_targets_drawn(&quad, Some(&fs)).is_err(), "a clear quad");
    let float = GlesDraw { target_format: 0, ..ok };
    assert_eq!(int_targets_drawn(&float, Some(&fs)), Err(REFUSE_NOT_A_MIX), "attachment 0 not integer");
}

/// Two integer layouts, the shape of `common.modf`'s `int` output beside an
/// `ivec2` one: an R32UI attachment beside an RG32UI one under the mixed key
/// of the two. The program writes register 0, then the pair 2-3 (a
/// two-dword target on an even register, 1 a hole), spans four registers,
/// and the back end draws it; under one layout's key it does not. R32UI
/// beside RGBA32UI passes the pixel's four registers: the mixed key of the
/// two compiles with output 0 in register 0 and output 1's four dwords
/// stored to tile buffer 0, and the back end draws that program and no
/// other.
#[test]
fn two_integer_layouts_are_drawn_under_their_mixed_key() {
    let src = "#version 300 es\n\
               flat in highp float vtx_out_out0;\n\
               flat in highp vec2 vtx_out_out1;\n\
               layout(location = 0) out highp uint o_out0;\n\
               layout(location = 1) out highp uvec2 o_out1;\n\
               void main (void)\n{\n\
               \to_out0 = floatBitsToUint(vtx_out_out0);\n\
               \to_out1 = floatBitsToUint(vtx_out_out1);\n\
               }\n";
    let key = shc_blend_key_mixed(&[u32_key(1), u32_key(2)]).expect("a mix");
    let rec = compile_for(src, key).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(rec.blend_key, key, "the variant's key in the record");
    assert_eq!(rec.num_outputs, 4, "registers 0 and 2-3: the span");
    assert_eq!(pixel_outputs(&rec.image), [32, 34, 35], "outputs 0, 2 and 3, once each");
    let fs = record(&rec);
    let mut d = executor_draw(GLES_SURF_R32UI, 2, &fs);
    d.targets[1].format = GLES_SURF_RG32UI;
    assert_eq!(int_targets_drawn(&d, Some(&fs)), Ok(()));
    let one = ShcShader { blend_key: u32_key(1), num_outputs: 2, ..fs };
    assert_eq!(int_targets_drawn(&d, Some(&one)), Err(REFUSE_NOT_A_MIX), "one layout's program");
    let short = ShcShader { num_outputs: 3, ..fs };
    assert_eq!(int_targets_drawn(&d, Some(&short)), Err(REFUSE_NOT_A_MIX), "fewer registers than the span");

    /* R32UI beside RGBA32UI (dEQP fragment_out.random.18's shape) */
    let wsrc = "#version 300 es\n\
                flat in highp float vtx_out_out0;\n\
                flat in highp vec4 vtx_out_out1;\n\
                layout(location = 0) out highp uint o_out0;\n\
                layout(location = 1) out highp uvec4 o_out1;\n\
                void main (void)\n{\n\
                \to_out0 = floatBitsToUint(vtx_out_out0);\n\
                \to_out1 = floatBitsToUint(vtx_out_out1);\n\
                }\n";
    let wkey = shc_blend_key_mixed(&[u32_key(1), u32_key(4)]).expect("a mix past the registers has its key");
    let wrec = compile_for(wsrc, wkey).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(wrec.blend_key, wkey);
    assert_eq!((wrec.num_outputs, wrec.num_tile_buffers), (1, 1), "register 0 and tile buffer 0");
    /* pixel output register 0 (special 32) is the one written; the stores'
     * `nop` ends the program */
    let wops = ops(&wrec.image);
    let written: Vec<u32> =
        wops.iter().filter_map(|(_, d)| d.filter(|(b, i)| *b == 0 && (32..36).contains(i)).map(|(_, i)| i)).collect();
    assert_eq!(written, [32], "output 0 alone in the registers: {wops:?}");
    assert_eq!(wops.last().map(|o| o.0), Some("nop"));
    assert_eq!(tile_stores(&wrec.image), 4, "output 1's four dwords");
    let wfs = record(&wrec);
    let mut wide = executor_draw(GLES_SURF_R32UI, 2, &wfs);
    wide.targets[1].format = GLES_SURF_RGBA32UI;
    assert_eq!(int_targets_drawn(&wide, Some(&wfs)), Ok(()));
    assert_eq!(int_targets_drawn(&wide, Some(&fs)), Err(REFUSE_NOT_A_MIX), "another list's program");
    let unstored = ShcShader { num_tile_buffers: 0, ..wfs };
    assert_eq!(int_targets_drawn(&wide, Some(&unstored)), Err(REFUSE_NOT_A_MIX), "nothing stored");
}
