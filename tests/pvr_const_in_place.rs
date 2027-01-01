// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! The PowerVR compiler's `fmad` and `fmul` read a shader constant from a
//! shared register instead of through a load of its own
//! (`powervr/prepare.rs`, `constants_in_place`; issue #1199).
//!
//! A number the hardware has no constant register for took a group that
//! loads it. Now it may sit in the shared registers right past the stage's
//! uniform array, where the draw appends it (`shaderc::compiler_constants`,
//! `GlProgram::append_constants`), and is read as a uniform is: in `fmad`
//! slots 0 and 2 and `fmul` slot 0, which gl_test case 270 ran on the board.
//!
//! * The three programs of glmark2 terrain this is for, in shaders of ours of
//!   the same shape (`TILT_SHIFT`, `BLOOM`, `NOISE`; glmark2's are GPL-3.0):
//!   their lengths without and with it, and that no program is longer, takes
//!   more temporaries or has more bytes.
//! * Values: both programs run on the byte model (tests/usc_exec) over the
//!   same inputs, the constants where the draw puts them and nowhere else,
//!   and every output register must hold the same bits.
//! * What keeps its load, and the programs that have no such registers.
//! * `the_glmark2_programs` (ignored: it reads the generated corpus,
//!   `GLMARK2_CORPUS`, default `build/glmark2-host/shaders`) does all of the
//!   above for every shader of glmark2 and prints each one's lengths.
//!
//! That a draw appends them: src/gl/draw/tests/compiler_constants.rs.
//! HOST-ONLY.
//!
//! ```text
//! cargo test --no-default-features --features host-test,gpu-powervr,shaderc-online --test pvr_const_in_place
//! ```
//!
//! gate: test host-test,gpu-powervr,shaderc-online
#![cfg(all(feature = "shaderc-online", feature = "gpu-powervr", not(feature = "report-es2")))]
use yakogl::shaderc::online::powervr::chain::{compile_fragment_for, compile_vertex};
use yakogl::shaderc::online::powervr::decode::for_each_group;
use yakogl::shaderc::online::powervr::isa::ops_for;
use yakogl::shaderc::online::powervr::operands::srcs;
use yakogl::shaderc::online::powervr::sel::Bank;
use yakogl::shaderc::online::sema::Stage;
use yakogl::shaderc::online::{lower, store};
use yakogl::shaderc::{
    compiler_constants, set_constants_appended, shc_blend_key, ShcShader, COMPILER_CONSTANTS_MAX, SHC_BF_CONST_COLOR,
    SHC_BF_ONE, SHC_BF_SRC_ALPHA, SHC_BF_ZERO, SHC_BLEND_ADD,
};

mod usc_exec;

/// The compiler keeps its output in one arena that every compile resets, and
/// the switch is the process's.
static COMPILING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A read of a shared register past the uniform array (the constants', or in
/// a program without any, the driver's): the operation, its slot and the
/// register's number from there.
type Read = (&'static str, usize, usize);

struct Program {
    image: Vec<u8>,
    groups: usize,
    /// The groups that load a number.
    loads: usize,
    temps: u16,
    consts: Vec<u32>,
    /// The samplers' descriptors and the uniform array, in dwords: where the
    /// constants start.
    samplers: usize,
    end: usize,
    reads: Vec<Read>,
}

/// `src` compiled for whoever appends the constants (`on`) or does not.
fn compile(stage: Stage, src: &str, key: u32, on: bool) -> Program {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            set_constants_appended(self.0);
        }
    }
    let _back = Back(set_constants_appended(on));
    store::with_scratch(|a| {
        let _keep = store::begin_keep().expect("keep");
        let text = a.alloc_str(src).unwrap();
        let l = lower::compile_to_ir(a, stage, text).unwrap_or_else(|e| panic!("{}\n{src}", e.msg));
        let rec: ShcShader = if matches!(stage, Stage::Vertex) {
            compile_vertex(&l.module, &l.reflection, a)
        } else {
            compile_fragment_for(&l.module, &l.reflection, a, key)
        }
        .unwrap_or_else(|e| panic!("chain: {e:?}\n{src}"));
        let image: Vec<u8> = rec.usc_words().iter().flat_map(|w| w.to_le_bytes()).collect();
        let samplers = rec.sampler_bindings().count();
        let end = 20 * samplers + usize::from(rec.uniform_dwords);
        let (mut loads, mut reads) = (0, Vec::new());
        let groups = for_each_group(&image, |_, g| {
            let op = g.instrs().filter_map(|(_, ph, r)| ops_for(r, ph).next()).map(|o| o.name).next().unwrap_or("?");
            loads += usize::from(op == "bbyp0bm_imm32");
            for (slot, s) in g.lower.as_ref().map(srcs).unwrap_or_default().iter().enumerate() {
                let Some(s) = s.filter(|s| s.bank == Bank::Shared.hw() && s.index as usize >= end) else { continue };
                reads.push((op, slot, s.index as usize - end));
            }
            Ok(())
        })
        .expect("our own bytes decode");
        let consts = compiler_constants(&rec).to_vec();
        Program { image, groups, loads, temps: rec.temps, consts, samplers, end, reads }
    })
    .unwrap()
}

/// `src` both ways: never longer, only slots the board ran, every constant
/// read, and the same bits in every output over `seeds` inputs.
fn both(stage: fn() -> Stage, src: &str, key: u32, seeds: u32) -> [Program; 2] {
    let [off, on] = [false, true].map(|on| compile(stage(), src, key, on));
    assert!(off.consts.is_empty(), "nobody appends them\n{src}");
    assert!(on.temps <= off.temps, "temporaries {} -> {}\n{src}", off.temps, on.temps);
    assert!(on.image.len() <= off.image.len(), "bytes {} -> {}\n{src}", off.image.len(), on.image.len());
    assert!(on.consts.len() <= COMPILER_CONSTANTS_MAX, "{}", on.consts.len());
    if on.consts.is_empty() {
        assert_eq!(on.image, off.image, "nothing moved\n{src}");
        return [off, on];
    }
    assert!(on.groups < off.groups, "groups {} -> {}\n{src}", off.groups, on.groups);
    assert_eq!((off.samplers, off.end), (on.samplers, on.end));
    for r in &on.reads {
        assert!(matches!((r.0, r.1), ("fmad", 0 | 2) | ("fmul", 0)), "{r:?}: no board ran it\n{src}");
    }
    for k in 0..on.consts.len() {
        assert!(on.reads.iter().any(|r| r.2 == k), "constant {k} is read by nothing\n{src}");
    }
    assert!(on.reads.iter().all(|r| r.2 < on.consts.len()), "{:?}\n{src}", on.reads);

    let mut compared = 0;
    for run in 0..seeds {
        let mut inp = match run % 4 {
            0 => usc_exec::Inputs::new(run),
            1 => usc_exec::Inputs::small(run),
            2 => usc_exec::Inputs::positive(run),
            _ => usc_exec::Inputs::mixed_from(run, &[0.5, 2.0]),
        };
        for s in 0..on.samplers {
            inp.shared[20 * s..20 * s + 4].copy_from_slice(&usc_exec::tex_state(1000 + s as u32));
        }
        /* W is a divisor */
        inp.coeff[0] = (1.0 + run as f32 / 8.0).to_bits();
        let want = usc_exec::run_binary(&off.image, &inp, true);
        inp.shared[on.end..on.end + on.consts.len()].copy_from_slice(&on.consts);
        let got = usc_exec::run_binary(&on.image, &inp, true);
        let (want, got) = match (want, got) {
            (Ok(w), Ok(g)) => (w, g),
            /* a look-up at a NaN or past the model's range, alike in both */
            (Err(w), Err(g)) if !w.contains("no model") => {
                assert_eq!(w, g, "run {run}\n{src}");
                continue;
            }
            (w, g) => panic!("run {run}: {:?} / {:?}\n{src}", w.err(), g.err()),
        };
        assert!(!want.is_empty() && want.keys().eq(got.keys()), "run {run}: the same outputs\n{src}");
        compared += 1;
        for (k, w) in &want {
            let (w, g) = (f32::from_bits(*w), f32::from_bits(got[k]));
            /* which NaN an operation returns is not defined */
            assert!(
                w.to_bits() == g.to_bits() || (w.is_nan() && g.is_nan()),
                "run {run}, output {k}: {w} / {g}\n{src}"
            );
        }
    }
    assert!(compared > 0, "no run reached an output\n{src}");
    [off, on]
}

fn fragment() -> Stage {
    Stage::Fragment
}

fn vertex() -> Stage {
    Stage::Vertex
}

/* ---- the three programs ---------------------------------------------------- */

/// A blur of `2 * weights.len() - 1` look-ups along y, each step scaled by
/// the distance from `focus`, as terrain's tilt-shift and bloom passes are:
/// every number is a constant and the program has no uniform.
fn blur(step: f32, focus: f32, weights: &[f32]) -> String {
    let last = weights.len() as i32 - 1;
    let taps: Vec<String> = (-last..=last)
        .map(|k| format!("texture2D(image, at + vec2(0.0, {k}.0 * d)) * {:?}", weights[k.unsigned_abs() as usize]))
        .collect();
    format!(
        "precision mediump float;\nuniform sampler2D image;\nvarying vec2 uv;\nvoid main() {{\n\
         vec2 at = uv;\nfloat d = {step:?} * abs({focus:?} - at.y) / abs(1.0 - {focus:?});\n\
         vec4 sum = {};\ngl_FragColor = vec4(sum.xyz, 1.0);\n}}\n",
        taps.join(" +\n")
    )
}

fn tilt_shift() -> String {
    blur(0.0017, 0.5, &[0.161, 0.153, 0.124, 0.088, 0.0545])
}

fn bloom() -> String {
    blur(0.0039, 0.0, &[0.213, 0.206, 0.1875])
}

/// Gradient noise summed over octaves, whose numbers go to sums, floors and
/// comparisons as much as to products.
const NOISE: &str = "precision highp float;\nuniform float time;\nuniform vec2 scale;\nvarying vec2 uv;\n\
    vec3 wrap(vec3 x) { return x - floor(x * 0.00346) * 289.0; }\n\
    vec3 shuffle(vec3 x) { return wrap((x * 34.0 + 1.0) * x); }\n\
    float noise(vec3 p) {\n\
      vec3 cell = floor(p + dot(p, vec3(0.3333)));\n\
      vec3 a = p - cell + dot(cell, vec3(0.1667));\n\
      vec3 h = shuffle(shuffle(cell) + cell.yzx);\n\
      vec3 g = fract(h * 0.0244) * 2.0 - 1.0;\n\
      vec3 n = 1.7928 - 0.8537 * (g * g + a * a);\n\
      vec3 m = max(0.6 - a * a, 0.0);\n\
      return 42.0 * dot(m * m, g * n);\n\
    }\n\
    void main() {\n\
      vec3 p = vec3(uv * scale, time);\n\
      float sum = noise(p) + 0.47 * noise(p * 2.17) + 0.23 * noise(p * 4.31);\n\
      gl_FragColor = vec4(vec3(sum * 0.37 + 0.41), 1.0);\n\
    }\n";

#[test]
fn terrains_blurs_load_no_constant() {
    for (name, src, groups) in [("tilt-shift", tilt_shift(), [88, 77]), ("bloom", bloom(), [53, 47])] {
        let [off, on] = both(fragment, &src, 0, 64);
        println!("{name}: {} -> {} groups, {} -> {} temporaries", off.groups, on.groups, off.temps, on.temps);
        /* as many groups as glmark2's own */
        assert_eq!([off.groups, on.groups], groups, "{name}");
        assert_eq!((off.loads, on.loads), (groups[0] - groups[1], 0), "{name}");
        assert_eq!(on.consts.len(), off.loads, "{name}: a register a number");
    }
}

#[test]
fn noise_loads_the_constants_only_products_read_no_more() {
    let [off, on] = both(fragment, NOISE, 0, 64);
    println!("noise: {} -> {} groups, {} -> {} temporaries", off.groups, on.groups, off.temps, on.temps);
    assert!(on.loads < off.loads, "{} -> {}", off.loads, on.loads);
    assert_eq!(off.groups - on.groups, off.loads - on.loads, "a load a group");
}

/* ---- what moves and what does not ------------------------------------------ */

/// `o = e` over the varying `v` and the uniform `u`.
fn shader(e: &str) -> String {
    format!("precision highp float;\nvarying vec4 v;\nuniform vec4 u;\nvoid main() {{ gl_FragColor = vec4({e}); }}\n")
}

#[test]
fn a_product_reads_a_constant_where_it_reads_a_uniform() {
    for (e, want) in [
        ("0.3 * v.x + v.y", vec![("fmad", 0, 0.3)]),
        ("v.x * 0.3 + v.y", vec![("fmad", 0, 0.3)]),
        ("v.x * v.y + 0.3", vec![("fmad", 2, 0.3)]),
        ("v.x * v.y - 0.3", vec![("fmad", 2, 0.3)]),
        ("v.x * 0.3 + 0.7", vec![("fmad", 0, 0.3), ("fmad", 2, 0.7)]),
        ("v.x * 0.3 + 0.3", vec![("fmad", 0, 0.3), ("fmad", 2, 0.3)]),
        ("v.x * 0.3", vec![("fmul", 0, 0.3)]),
        ("-v.x * 0.3", vec![("fmul", 0, 0.3)]),
        /* beside a uniform in the other slot */
        ("v.x * u.x + 0.3", vec![("fmad", 2, 0.3)]),
        ("v.x * 0.3 + u.x", vec![("fmad", 0, 0.3)]),
    ] {
        let [_, on] = both(fragment, &shader(e), 0, 64);
        let mut got: Vec<(&str, usize, f32)> =
            on.reads.iter().map(|(op, slot, k)| (*op, *slot, f32::from_bits(on.consts[*k]).abs())).collect();
        got.sort_by_key(|r| r.1);
        assert_eq!(got, want, "{e}");
        assert_eq!(on.loads, 0, "{e}");
    }
}

#[test]
fn a_constant_something_else_reads_keeps_its_load() {
    for e in [
        /* a sum, a comparison, a function, the colour itself */
        "v.x + 0.3",
        "max(v.x, 0.3)",
        "v.x < 0.3 ? v.y : v.z",
        "v.x, v.y, v.z, 0.3",
        /* its other reader needs the register anyway */
        "v.x * 0.3 * max(v.y, 0.3)",
        /* slot 0 holds a uniform already */
        "u.x * 0.3",
        /* a number the hardware has */
        "v.x * 0.5 + 2.0",
    ] {
        let [_, on] = both(fragment, &shader(e), 0, 1);
        assert!(on.consts.is_empty(), "{e}: {:?}", on.reads);
    }
}

/// The allocator can need more temporaries without the loads: such a program
/// keeps them, though it would have two groups less.
#[test]
fn no_program_takes_more_temporaries_for_it() {
    let [_, on] = both(fragment, &shader("vec4(v.xy * 0.3 + 0.7, 0.0, 1.0) * u"), 0, 1);
    assert_eq!((on.loads, on.consts.len()), (2, 0));
}

/// A read in place is two bytes longer, a load is twelve: six readers are
/// worth it, seven are not.
#[test]
fn a_constant_with_many_readers_keeps_its_load() {
    for (n, moves) in [(1, true), (6, true), (7, false), (12, false)] {
        let e = (0..n).fold("v.x".to_string(), |e, _| format!("(({e}) * 0.3 + v.y)"));
        let [_, on] = both(fragment, &shader(&e), 0, 16);
        assert_eq!(!on.consts.is_empty(), moves, "{n} readers");
    }
}

/// More numbers than registers: the first ones move and the rest are loaded.
#[test]
fn no_more_constants_than_the_draw_has_room_for() {
    let e = (0..COMPILER_CONSTANTS_MAX + 5).fold("v.x".to_string(), |e, k| format!("(({e}) * 0.{}3 + v.y)", 11 + k));
    let [off, on] = both(fragment, &shader(&e), 0, 16);
    assert_eq!((off.loads, on.loads), (COMPILER_CONSTANTS_MAX + 5, 5));
    assert_eq!(on.consts.len(), COMPILER_CONSTANTS_MAX);
}

/// sh255 is the last register a product can name.
#[test]
fn no_constant_past_sh255() {
    for (pad, moved) in [(60, 2), (62, 2), (63, 0), (70, 0)] {
        let src = format!(
            "precision highp float;\nvarying vec4 v;\nuniform vec4 u;\nuniform vec4 pad[{pad}];\n\
             void main() {{ gl_FragColor = vec4(v.x * 0.3 + 0.7 + pad[0].x * u.x); }}\n"
        );
        let [_, on] = both(fragment, &src, 0, 4);
        assert_eq!(on.consts.len(), moved, "{pad}");
        assert!(moved == 0 || on.end + moved <= 256, "{pad}: from sh{}", on.end);
    }
}

/// Programs whose registers past the uniforms are the driver's, or whose
/// draw uploads nothing.
#[test]
fn a_program_without_the_registers_loads_its_constants() {
    let head = "precision highp float;\nvarying vec4 v;\nuniform vec4 u;\n";
    for src in [
        format!("{head}void main() {{ if (v.w < u.x) discard; gl_FragColor = vec4(v.x * 0.3); }}"),
        format!("{head}void main() {{ gl_FragColor = vec4(v.x * 0.3 + gl_FragCoord.y * u.x); }}"),
        format!("{head}void main() {{ gl_FragColor = vec4(v.x * 0.3 + (gl_FrontFacing ? u.x : u.y)); }}"),
        "precision highp float;\nvarying vec4 v;\nvoid main() { gl_FragColor = vec4(v.x * 0.3); }".into(),
        "#version 300 es\nprecision highp float;\nin vec4 v;\nuniform vec4 u;\nuniform B { vec4 b; };\nout vec4 o;\n\
         void main() { o = vec4(v.x * 0.3) + b * u; }"
            .into(),
    ] {
        let [off, on] = [false, true].map(|on| compile(Stage::Fragment, &src, 0, on));
        assert!(on.consts.is_empty(), "{src}");
        assert_eq!(off.image, on.image, "{src}");
    }
}

/// `glBlendColor` takes the four dwords past the uniforms: the constants
/// follow it, and the record counts it.
#[test]
fn a_blend_variants_constants_follow_the_blend_colour() {
    let plain = shader("v.x * 0.3 + 0.7");
    let key = |src, dst| shc_blend_key(src, dst, SHC_BF_ONE, SHC_BF_ZERO, SHC_BLEND_ADD, SHC_BLEND_ADD);
    for (key, end) in [(0, 4), (key(SHC_BF_SRC_ALPHA, SHC_BF_ONE), 4), (key(SHC_BF_CONST_COLOR, SHC_BF_ONE), 8)] {
        let [_, on] = both(fragment, &plain, key, 32);
        assert_eq!((on.end, on.consts.len()), (end, 2), "{key:#x}");
    }
}

#[test]
fn a_vertex_shader_reads_its_constants_in_place() {
    let src = "attribute vec4 p;\nattribute vec3 n;\nuniform mat4 m;\nvarying vec4 c;\nvoid main() {\n\
               gl_Position = m * p;\nc = vec4(n * 0.37 + 0.63, p.x * 0.29);\n}\n";
    let [off, on] = both(vertex, src, 0, 64);
    assert_eq!((on.end, on.consts.len()), (16, 3));
    assert_eq!((off.loads, on.loads), (3, 0));
}

/* ---- glmark2's own ---------------------------------------------------------- */

#[test]
#[ignore = "needs the glmark2 corpus: GLMARK2_CORPUS (tools/hostharness/glmark2/run.sh)"]
fn the_glmark2_programs() {
    let dir = std::env::var("GLMARK2_CORPUS").unwrap_or_else(|_| "build/glmark2-host/shaders".into());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .map(|f| f.expect("an entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "glsl"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "{dir} holds no shader");
    let mut tilt_shift = 0;
    for f in files {
        let name = f.file_name().expect("a file").to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&f).expect("a text");
        let [off, on] = both(if name.contains(".vert.") { vertex } else { fragment }, &src, 0, 16);
        println!(
            "{name}: groups {} -> {}, loads {} -> {}, temporaries {} -> {}, bytes {} -> {}",
            off.groups,
            on.groups,
            off.loads,
            on.loads,
            off.temps,
            on.temps,
            off.image.len(),
            on.image.len()
        );
        if name.contains(".frag.") {
            /* blended; with glBlendColor too, which the compiler refuses
             * beside the driver's words */
            let drivers = ["gl_FragCoord", "gl_FrontFacing", "discard"].iter().any(|w| src.contains(w));
            let factors = [SHC_BF_SRC_ALPHA, SHC_BF_CONST_COLOR];
            for &src_factor in if drivers { &factors[..1] } else { &factors[..] } {
                let key = shc_blend_key(src_factor, SHC_BF_ONE, SHC_BF_ONE, SHC_BF_ZERO, SHC_BLEND_ADD, SHC_BLEND_ADD);
                both(fragment, &src, key, 4);
            }
        }
        /* the nine-tap blurs */
        if name.starts_with("terrain-") && src.contains("Kernel4") {
            tilt_shift += 1;
            assert!(on.groups < off.groups && on.loads == 0, "{name}");
        }
    }
    assert_eq!(tilt_shift, 2, "terrain's two tilt-shift passes");
}
