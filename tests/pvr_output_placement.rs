// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! A fragment colour is built in the registers it is packed from
//! (docs/notes/pvr-terrain-heavy-kick.md, fix 14; issue #1199): the register
//! allocator aims for four consecutive temporaries for the components of one
//! output (`powervr/alloc.rs` `Windows`), and the builder moves only a
//! component that is not in its place (`powervr/assemble.rs`
//! `place_colours`). The components of one vertex output get the same, so
//! that one `uvsw.write` writes them.
//!
//! Each case says how many moves its program makes before the pack. Each
//! program then runs on the byte model (tests/usc_exec) and the front
//! end's IR on the interpreter (tests/usc_exec/ir.rs) over the same inputs,
//! and every pixel output register must hold the same value. What a
//! placement can get wrong is a component overwritten before it is read, so
//! the inputs make every component differ.
//!
//! The chain builds a colour's tail again in low temporaries when the file
//! is nearly full. `YAKOGL_FRAGMENT_TAIL_LOW=1` makes it do so for every
//! shader, and `the_relocated_tail_gives_the_same_pixels` runs this file's
//! other tests once more with it. HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_output_placement
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::ir::IoSlot;
use yakogl::shaderc::online::powervr::abi::vtxin_reg;
use yakogl::shaderc::online::powervr::chain::{compile_fragment_for, compile_fragment_multi, compile_vertex};
use yakogl::shaderc::online::powervr::decode::{decode_group, Group};
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::dsts;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{
    shc_blend_key, ShcShader, SHC_BF_INV_SRC_ALPHA, SHC_BF_ONE, SHC_BF_SRC_ALPHA, SHC_BLEND_ADD, SHC_FS_META_DEFAULT,
    SHC_NO_META, SHC_RT_RGBA8,
};
use yakogl::target_key::shc_blend_key_multi;

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// SRC_ALPHA, ONE_MINUS_SRC_ALPHA on colour; ONE, ONE_MINUS_SRC_ALPHA on alpha.
const OVER: u32 = shc_blend_key(
    SHC_BF_SRC_ALPHA,
    SHC_BF_INV_SRC_ALPHA,
    SHC_BF_ONE,
    SHC_BF_INV_SRC_ALPHA,
    SHC_BLEND_ADD,
    SHC_BLEND_ADD,
);
/// An RGBA8 draw buffer of a multi key, every channel written.
const SLOT: u32 = 0x10 | SHC_RT_RGBA8 << 2;
/// The pixel under a blended draw, output register 0's and 1's.
const UNDER: [[u8; 4]; 2] = [[32, 229, 77, 51], [153, 13, 250, 115]];

/// What one fragment case is compiled for.
#[derive(Clone, Copy, PartialEq)]
enum Key {
    Plain,
    /// One RGBA8 target under [`OVER`].
    Over,
    /// Two RGBA8 targets, each under [`OVER`].
    OverBoth,
}

/// The input called `name`, component `k`: in (0.1, 0.9), different for
/// every name and component.
fn input(seed: u32, name: &str, k: u32) -> f32 {
    let h = name.bytes().fold(seed.wrapping_mul(7919) ^ k.wrapping_mul(0x9e37_79b9), |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    0.1 + 0.8 * ((h >> 7) % 4099) as f32 / 4099.0
}

fn c_name(n: &[core::ffi::c_char]) -> String {
    n.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect()
}

fn code_of(rec: &ShcShader) -> Vec<u8> {
    // SAFETY: the record's code lives in `keep`, `usc_dw` dwords.
    let code = unsafe { core::slice::from_raw_parts(rec.usc, rec.usc_dw as usize) };
    code.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The record's uniforms into the shared file, where the driver puts them.
fn place_uniforms(inp: &mut usc_exec::Inputs, rec: &ShcShader, seed: u32) {
    if rec.num_uniforms == 0 {
        return;
    }
    // SAFETY: the record's rows live in `keep`.
    let rows = unsafe { core::slice::from_raw_parts(rec.uniforms, rec.num_uniforms as usize) };
    for u in rows {
        for k in 0..u32::from(u.dwords) {
            inp.shared[usize::from(u.dword_off) + k as usize] = input(seed, &c_name(&u.name), k).to_bits();
        }
    }
}

/// How many groups of `image` hold the one operation `name` and pass `which`.
fn count(image: &[u8], name: &str, which: impl Fn(&Group) -> bool) -> usize {
    let (mut off, mut n) = (0, 0);
    while off < image.len() {
        let g = decode_group(image, off).expect("our own bytes decode");
        let mut names = g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next().map(|o| o.name));
        n += usize::from(names.next() == Some(name) && names.next().is_none() && which(&g));
        off += g.total;
    }
    n
}

/// The tail's moves: the groups that only move into a temporary right before
/// the colours are packed or, blended, before the first is clamped. (A move
/// before the arithmetic brings a uniform to an operand that cannot name
/// it.) The clamp is an `fadd` of 0.0 with a saturated result.
fn moves(image: &[u8]) -> usize {
    const TEMP: u32 = 1;
    let (mut off, mut run) = (0, 0);
    while off < image.len() {
        let g = decode_group(image, off).expect("our own bytes decode");
        let ops: Vec<_> = g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next().map(|o| (o.name, r))).collect();
        let moves = ops.iter().map(|o| o.0).eq(["mbyp"])
            && g.dst.as_ref().is_some_and(|r| dsts(r).iter().flatten().any(|o| o.bank == TEMP));
        if ops
            .iter()
            .any(|(n, r)| (*n == "pck" && g.hdr.get("rpt") == Some(4)) || (*n == "fadd" && r.get("sat") == Some(1)))
        {
            return run;
        }
        run = if moves { run + 1 } else { 0 };
        off += g.total;
    }
    panic!("a program that packs nothing")
}

/// The RGBA8 pixel `src` blends to over `under`, by GL's formula for
/// [`OVER`]; `src` itself when `under` is `None`.
fn pixel(src: [f32; 4], under: Option<[u8; 4]>) -> [i32; 4] {
    let s = src.map(|x| x.clamp(0.0, 1.0));
    core::array::from_fn(|k| {
        let x = match under {
            None => s[k],
            Some(d) => s[k] * if k == 3 { 1.0 } else { s[3] } + f32::from(d[k]) / 255.0 * (1.0 - s[3]),
        };
        (x.clamp(0.0, 1.0) * 255.0).round() as i32
    })
}

/// Compile `src` for `key`; its moves; and its pixels against the IR's for
/// eight sets of inputs. Returns the moves, the temporaries, and how many of
/// the eight the shader discarded.
fn run(src: &str, key: Key) -> Result<(usize, u32, usize), String> {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Fragment, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let rec = match key {
            Key::Plain => compile_fragment_for(&l.module, &l.reflection, a, 0),
            Key::Over => compile_fragment_for(&l.module, &l.reflection, a, OVER),
            Key::OverBoth => {
                let key = shc_blend_key_multi(OVER, [SLOT, SLOT, 0, 0]).expect("a multi key");
                compile_fragment_multi(&l.module, &l.reflection, a, key)
            }
        }
        .map_err(|e| format!("{e:?}"))?;
        let image = code_of(&rec);
        let mut discarded = 0;
        for seed in 0..8 {
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            place_uniforms(&mut inp, &rec, seed);
            if rec.meta_off != SHC_NO_META {
                inp.shared[usize::from(rec.meta_off)] = SHC_FS_META_DEFAULT;
            }
            inp.pixout = u32::from_le_bytes(UNDER[0]);
            inp.pixout1 = u32::from_le_bytes(UNDER[1]);
            inp.coeff[0] = 1.0f32.to_bits();
            let mut at = 4;
            for v in &rec.varyings[..rec.num_varyings as usize] {
                for c in 0..usize::from(v.components) {
                    inp.coeff[at + 4 * c] = input(seed, &c_name(&v.name), c as u32).to_bits();
                }
                at += 4 * usize::from(v.components);
            }
            let ours = usc_exec::run_binary(&image, &inp, true).unwrap_or_else(|e| panic!("byte model: {e}\n{src}"));
            let want = usc_exec::ir::run_ir(
                &l.module,
                &usc_exec::ir::IrInputs {
                    input: &|slot, c| {
                        let io = l.module.inputs.iter().find(|io| IoSlot::Varying(io.location) == slot);
                        io.map_or(0, |io| input(seed, io.name, c).to_bits())
                    },
                    uniform: &|d| {
                        let mut us = l.reflection.uniforms.iter();
                        let u = us.find(|u| (u.dword_off..u.dword_off + u.dwords).contains(&d));
                        u.map_or(0, |u| input(seed, u.name, u32::from(d - u.dword_off)).to_bits())
                    },
                    marker: &|_| 0,
                },
            )
            .expect("the IR runs");
            /* the feedback a shader that discards gives for a kept pixel */
            let killed = rec.meta_off != SHC_NO_META && !ours.contains_key(&usc_exec::FEEDBACK);
            assert_eq!(killed, want.discarded, "seed {seed}: the discard\n{src}");
            if killed {
                discarded += 1;
                continue;
            }
            let written = ours.keys().filter(|k| **k < 4).count();
            assert_eq!(written, want.outputs.len(), "the pixel output registers written\n{src}");
            for (slot, lanes) in &want.outputs {
                let IoSlot::FragColor(loc) = *slot else { panic!("{slot:?}") };
                let colour = lanes.map(|l| f32::from_bits(l.expect("stored").0));
                let under = (key != Key::Plain).then_some(UNDER[usize::from(loc)]);
                let want = pixel(colour, under);
                let got = ours[&u32::from(loc)].to_le_bytes().map(i32::from);
                /* one step: a product and a sum may round once or twice */
                let near = (0..4).all(|k| (got[k] - want[k]).abs() <= 1);
                assert!(near, "seed {seed}, output {loc}: {got:?}, the IR {want:?} of {colour:?}\n{src}");
            }
        }
        Ok((moves(&image), u32::from(rec.temps), discarded))
    })
    .unwrap()
}

/// A shader over the varying `v` and the uniforms `a`, `b`. A body that
/// reads `q` is given it, made from eight values that live at once: a
/// placement never takes more temporaries than the program had, and a
/// component that is moved into place needs a register of its own at the
/// end, which a shader this busy has to spare.
fn shader(outs: &str, body: &str) -> String {
    let busy = if body.contains('q') {
        let defs: String =
            (0..8).map(|i| format!("float t{i} = v.x * v.y + v.{};\n", ["x", "y", "z", "w"][i % 4])).collect();
        let uses: String = (0..8).rev().map(|i| format!("q = q * v.z + t{i};\n")).collect();
        format!("{defs}float q = v.w;\n{uses}q = 1.0 / (1.0 + q);\n")
    } else {
        String::new()
    };
    format!(
        "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform vec4 a, b;\n{outs}\nvoid main() {{\n{busy}{body}\n}}\n"
    )
}
const ONE: &str = "layout(location = 0) out vec4 o;";
const TWO: &str = "layout(location = 0) out vec4 o;\nlayout(location = 1) out vec4 p;";

/// Every case, and the moves it may have.
fn check(cases: &[(&str, &str, Key, usize)]) {
    for &(outs, body, key, want) in cases {
        let (n, ..) = run(&shader(outs, body), key).unwrap_or_else(|e| panic!("refused: {e}\n{body}"));
        assert_eq!(n, want, "moves\n{body}");
    }
}

/// Four computed components, in any order and with values that outlive some
/// of them: the pack reads them where they were computed.
#[test]
fn four_computed_components_need_no_move() {
    check(&[
        (ONE, "o = v * a + b;", Key::Plain, 0),
        (ONE, "o = vec4(v.x * a.y, v.y + a.x, v.z * v.w, max(v.w, b.x));", Key::Plain, 0),
        /* alpha first, and read by the others */
        (ONE, "float w = v.w * a.w; vec3 c = v.xyz * w + b.xyz; o = vec4(c, w);", Key::Plain, 0),
        /* last component first, each read by the next */
        (
            ONE,
            "float w = v.w * a.x; float z = w * v.z + a.y; float y = z * v.y + a.z; o = vec4(y * v.x + a.w, y, z, w);",
            Key::Plain,
            0,
        ),
        /* short-lived values between them */
        (
            ONE,
            "float x = v.x * a.x; float t = v.y * v.z + b.x; float u = t * t + v.w; \
             float y = u * t; float s = sqrt(u) + t; o = vec4(x, y, s * u, s + x);",
            Key::Plain,
            0,
        ),
    ]);
}

/// One move for each component that cannot be where it was computed: a value
/// that is two components, a constant and a uniform.
#[test]
fn only_a_component_with_no_place_of_its_own_is_moved() {
    check(&[
        (ONE, "float n = v.x * q; o = vec4(n, v.y * a.y, n, v.w * a.w);", Key::Plain, 1),
        (ONE, "float n = v.x * q; o = vec4(n, n, n, v.w * a.w);", Key::Plain, 2),
        (ONE, "o = vec4(v.xyz * q, 1.0);", Key::Plain, 1),
        (ONE, "o = vec4(v.xyz * a.xyz, 1.0);", Key::Plain, 1),
        (ONE, "o = vec4(0.5, v.yzw * q);", Key::Plain, 1),
        (ONE, "o = vec4(v.x * q, b.y, v.zw * a.zw);", Key::Plain, 1),
        (ONE, "float n = v.x * q; o = vec4(n, b.y, n, 1.0);", Key::Plain, 3),
        /* no component is in a temporary */
        (ONE, "o = vec4(b.x, 0.5, b.y, 1.0);", Key::Plain, 4),
        /* iterated varyings: as they are, and with one of them elsewhere */
        (ONE, "o = v;", Key::Plain, 0),
        /* the constant is made a value of its own here, and the register
         * after v.z is the iterator's for v.w */
        (ONE, "o = vec4(v.xyz, 1.0);", Key::Plain, 2),
        (ONE, "o = v.yxwz;", Key::Plain, 4),
    ]);
}

/// A blend writes its result over the colour and reads the source's alpha
/// again after the first channels are written.
#[test]
fn a_blended_colour_is_built_in_place() {
    check(&[
        (ONE, "o = v * a + b * 0.25;", Key::Over, 0),
        (ONE, "float w = v.w * a.w; o = vec4(v.xyz * w, w);", Key::Over, 0),
        (ONE, "float n = v.x * q; o = vec4(n, v.yz * a.yz, n);", Key::Over, 1),
        (ONE, "o = vec4(v.xyz * q, b.w);", Key::Over, 1),
        (ONE, "o = vec4(v.xyz * a.xyz, 1.0);", Key::Over, 1),
    ]);
}

/// The kill flag is read after the pack: no component takes its register.
#[test]
fn a_shader_that_discards_keeps_its_flag() {
    let mut kills = 0;
    for (body, key, want) in [
        ("if (v.x < a.y) discard; o = v * a + b;", Key::Plain, 0),
        /* the alpha goes through alpha-to-one's select: a computed value */
        ("if (v.x < a.y) discard; o = vec4(v.xyz * a.xyz, 1.0);", Key::Plain, 0),
        ("float n = v.x * q; if (n < 0.05) discard; o = vec4(n, v.y * a.y, n, 0.5);", Key::Plain, 1),
        /* c as computed is already in place for a blend, which takes the
         * alpha from before the select: that stays, and the selected alpha
         * is moved */
        ("vec4 c = v * a + b; if (c.w < 0.8) discard; o = c;", Key::Plain, 1),
    ] {
        let (n, _, k) = run(&shader(ONE, body), key).unwrap_or_else(|e| panic!("refused: {e}\n{body}"));
        assert_eq!(n, want, "moves\n{body}");
        assert!(k < 8, "every pixel is discarded\n{body}");
        kills += k;
    }
    assert!(kills > 0, "no pixel is discarded");
    /* blended, its alpha is the one before alpha-to-one: no count */
    let body = "if (v.x < a.y) discard; o = vec4(v.xyz * a.xyz, v.w * a.w);";
    run(&shader(ONE, body), Key::Over).unwrap_or_else(|e| panic!("refused: {e}\n{body}"));
}

/// Two targets each have their own registers.
#[test]
fn two_targets_are_each_built_in_place() {
    for key in [Key::Plain, Key::OverBoth] {
        check(&[
            (TWO, "o = v * a; p = v * b;", key, 0),
            (TWO, "p = v.wzyx * b; o = v * a;", key, 0),
            /* each constant is made in its place, the second one last */
            (TWO, "o = vec4(v.xyz * q, 1.0); p = vec4(v.xyz * b.xyz, 0.5);", key, 1),
        ]);
    }
}

/// A value that is a component of both targets: right in each, blended or
/// not, where one target's blend writes over its own copy.
#[test]
fn a_value_in_two_targets_reaches_both() {
    for (body, most) in [
        ("float n = v.x * a.x; o = vec4(n, v.yzw * a.yzw); p = vec4(v.xyz * b.xyz, n);", 8),
        ("vec4 c = v * a; o = c; p = c;", 8),
        ("vec4 c = v * a; o = c; p = c.wzyx;", 8),
        /* the ninth makes the constant, right before the tail's */
        ("vec4 c = v * a; o = vec4(c.xyz, 1.0); p = vec4(1.0, c.yzw);", 9),
        ("o = v; p = v.wzyx;", 8),
    ] {
        for key in [Key::Plain, Key::OverBoth] {
            let (n, ..) = run(&shader(TWO, body), key).unwrap_or_else(|e| panic!("refused: {e}\n{body}"));
            assert!(n <= most, "{n} moves\n{body}");
        }
    }
}

/// Registers near the end of the file: `n` values all live until the colour.
fn pressure(n: usize) -> String {
    let defs: String = (0..n).map(|i| format!("float t{i} = v.x * u[{}] + v.y;\n", i % 64)).collect();
    /* each read once, the last defined first, so that all live at once */
    let uses: String = (0..n).rev().map(|i| format!("s = s * v.z + t{i};\n")).collect();
    format!(
        "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform float u[64];\nuniform vec4 a;\n{ONE}\n\
         void main() {{\n{defs}float s = 0.0;\n{uses}s *= 0.01; o = vec4(s, s * a.x + v.w, a.y * v.w, s + a.z);\n}}\n"
    )
}

/// The preference refuses no program and takes none past the file: 231
/// values live at once is the most a program of this shape was built with
/// when the allocator had no preference, in 236 temporaries. From 225 on the
/// chain makes room for the tail among the dead temporaries.
#[test]
fn the_preference_gives_way_at_the_end_of_the_file() {
    for n in [8, 180, 215, 220, 223, 224, 225, 228, 231] {
        let (_, temps, _) = run(&pressure(n), Key::Over).unwrap_or_else(|e| panic!("{n} values: {e}"));
        assert!(temps <= 252, "{n} values: {temps} temporaries");
    }
    let (_, temps, _) = run(&pressure(231), Key::Over).unwrap();
    assert!(temps <= 236, "{temps} temporaries");
}

/// The chain's other tail, in the dead temporaries below the allocator's
/// highest: the same pixels and, with a colour in place, the same moves.
#[test]
fn the_relocated_tail_gives_the_same_pixels() {
    const LOW: &str = "YAKOGL_FRAGMENT_TAIL_LOW";
    if std::env::var_os(LOW).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap()).env(LOW, "1").output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("test result: ok."), "{text}");
}

/// The computed components of one vertex output are written by one group,
/// and each dword gets the IR's value.
#[test]
fn a_computed_vertex_output_is_one_write() {
    let src = "#version 300 es\nlayout(location = 0) in vec4 q;\nuniform mat4 m;\nuniform vec4 a;\nout vec3 n;\n\
               void main() { vec4 p = m * q; n = p.zyx * a.xyz + q.w; gl_Position = p * a.w; }\n";
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, Stage::Vertex, text).unwrap_or_else(|e| panic!("{}", e.msg));
        let rec = compile_vertex(&l.module, &l.reflection, a).expect("compiles");
        let image = code_of(&rec);
        assert_eq!(count(&image, "uvsw.write", |_| true), 2, "one write for each output");
        for seed in 0..8 {
            let mut inp = usc_exec::sentinel_inputs(1.0e30);
            place_uniforms(&mut inp, &rec, seed);
            for c in 0..4 {
                inp.vtxin[usize::from(vtxin_reg(1, 0, c))] = input(seed, "q", c).to_bits();
            }
            let ours = usc_exec::run_binary(&image, &inp, true).expect("byte model");
            let want = usc_exec::ir::run_ir(
                &l.module,
                &usc_exec::ir::IrInputs {
                    input: &|_, c| input(seed, "q", c).to_bits(),
                    uniform: &|d| {
                        let mut us = l.reflection.uniforms.iter();
                        let u = us.find(|u| (u.dword_off..u.dword_off + u.dwords).contains(&d)).expect("a uniform");
                        input(seed, u.name, u32::from(d - u.dword_off)).to_bits()
                    },
                    marker: &|_| 0,
                },
            )
            .expect("the IR runs");
            for (slot, lanes) in &want.outputs {
                let (base, n) = if *slot == IoSlot::Position { (0, 4) } else { (4, 3) };
                for (k, lane) in lanes.iter().enumerate().take(n) {
                    let (x, y) = (f32::from_bits(lane.expect("stored").0), f32::from_bits(ours[&(base + k as u32)]));
                    assert!((x - y).abs() < 1e-5, "seed {seed} {slot:?}.{k}: {y}, the IR {x}");
                }
            }
        }
    })
    .unwrap();
}
