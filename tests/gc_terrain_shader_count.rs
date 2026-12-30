// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//! glmark2 terrain's eleven shaders (the ten draw, blur and overlay shaders and
//! the noise shader), and the one-statement shaders that isolate the causes of their length, through the
//! GC7000 online compiler: the instruction and temporary counts pinned
//! (`docs/notes/gc-terrain-shaders-rest.md`, plan #328 item
//! terrain-compiler-fix; the noise shader pinned by plan #421 item pin-noise).
//! Mesa etnaviv's `etna_shc` counts for the GC7000UL
//! are the comments; they are the target, not a pin. The pins include
//! `gc-shadow-refract-shaders.md`'s "The patch" (a copy fold and a scalar lane
//! merge, `src/shaderc/online/vivante/peephole.rs`) and the GC7000's
//! constant-loop unroll (`select.rs` `unrolled`, the note's rank 1) and the
//! fusion of a `mul` read once by an `add` into a `mad` (`select.rs`
//! `fuse_mul_add`, rank 3) and rank 2's rest (plan #421 item cc-copies:
//! `peephole.rs` `fold_copies` and `retarget_producers`, `alloc.rs`
//! `copy_source_dying_here`) and a blur tap's offset as one `mad` (`select.rs`
//! `fuse_tap_offsets`, rank 5'; plan #421 item cc-tapmad) and a `step`'s
//! `cmp`/`not`/`and` as `cmp`/`add` (`peephole.rs` `fold_step_masks`, plan
//! #370 item gc-noise-fix-1) and `x - a*b` as one `mad` through the negating
//! copy between (`select.rs` `fuse_mul_add`, item gc-noise-fix-2) and
//! `alloc.rs` `sink_definitions` stopping before a value live across its stop
//! point (item gc-temps-fix) and a read of a slot whose earlier stores were
//! constants, a sum's zero start among them, read as that constant
//! (`select.rs` `fold_constants`, item gc-frag-vert-fix) and an if-join's
//! false operand read as the constant the slot held before the `if`
//! (`select.rs` `slot_constant_before`, the same item) and adjacent
//! lane-by-lane instructions that write disjoint lanes of one register from
//! the same sources joined into one, and a producer retargeted past the copies
//! that join emptied (`peephole.rs` `merge_scalar_lanes` and
//! `retarget_producers`, item gc-lum-fix: luminance 6 to 3, noise 446 to 444)
//! and `1.0 - g` of a folded step `g = 1.0 - c` read as the compare `c` itself
//! (`peephole.rs` `fold_step_complements`, item gc-noise-fix-4: noise 444 to
//! 440) and a temporary born by a partial copy of a dying input placed in the
//! input's register (`alloc.rs` `partial_input_copy`, item gc-quadvert-temp:
//! quad.vert 3 temps to 2) and a `mad` whose two literals were placed in two
//! constant registers reading both from one register that holds them or has
//! room (`select.rs` `literals_in_one_register`, item gc-noise-fix-5:
//! taylorInvSqrt's `1.79 - 0.85 * r`, noise 440 to 436) and a temporary born
//! by a write of some of its lanes placed in a register that write reads for
//! the last time (`alloc.rs` `born_partial`, item gc-temps-fix-2: normalmap 5
//! temps to 4, noise 13 to 12, terrain.vert 9 to 8) and an output born by a
//! copy of an input read again later sharing the input's register (`alloc.rs`
//! `shares_input`, item gc-vert-fix: terrain.vert's `vUv = uv`, 40 to 39)
//! and a constructor's constant lane joined into the `mov` of an earlier
//! constant lane of the same register, both read from one constant-file
//! register (`select.rs` `join_constant_lanes`, item gc-noise-fix-6, rank K:
//! `permute`'s `vec4(0.0, a, b, 1.0)`, noise 436 to 424; v1 3 to 2) and a
//! copy `mov t, |c * x|` of a product by a positive immediate read as `c * |x|`
//! (`peephole.rs` `fold_abs_into_products`, item gc-noise-fix-7, A2) and, in a
//! program without branches, a producer retargeted past an earlier write of
//! its value (`peephole.rs` `retarget_producers`, the same item, O): noise
//! 424 to 422.
//!
//! One entry per shader, so two compiler changes touch the same line only
//! when they move the same shader. A change that moves one writes the
//! printed count into its line and says why in the commit message (the
//! commit message is the history). No total is kept: the run prints it.
//!
//! The glmark2 texts are GPL-3.0 and never committed: they are built here from
//! a glmark2 checkout (`GLMARK2_SRC`, its `data/shaders`) as glmark2's
//! `ShaderSource` and `blur-renderer.cpp` hand them to the driver (the note's
//! `gen_terrain.py`, the same text). The test
//! that reads them is `#[ignore]`d; run with `--include-ignored` it fails
//! without `GLMARK2_SRC`. The micro-shaders are this repository's own and
//! always run.
//!
//! In the gate, what this file reads of glmark2 is checked by the corpus row
//! (`tools/gate/rows/tools-glmark2-corpus.sh`): it generates the corpus, runs
//! this target with `--include-ignored`, `GLMARK2_CORPUS` and `GLMARK2_SRC`
//! set. The other test rows report what needs them as ignored (docs/ci.md,
//! section 3.1).
//!
//! ```text
//! GLMARK2_SRC=... cargo test --no-default-features --features host-test,gpu-vivante,shaderc-online --test gc_terrain_shader_count -- --include-ignored --nocapture
//! ```
#![cfg(all(feature = "shaderc-online", feature = "gpu-vivante"))]
use core::ffi::c_char;
use std::path::Path;
use std::sync::Mutex;
use yakogl::shaderc::{ShcShader, SHC_STAGE_FRAGMENT, SHC_STAGE_VERTEX};

/// The compiler keeps its output in one arena that every compile resets.
static COMPILING: Mutex<()> = Mutex::new(());

/// Instructions and temporaries of one compile.
fn count(stage: u32, src: &str) -> (u32, u32) {
    let _g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    yakogl::shaderc::online::backend::forget_compiled();
    let (mut sh, mut log) = (ShcShader::ZERO, [0 as c_char; 1024]);
    let text = format!("{src}\0");
    let f = yakogl::shaderc::online::SHC_ONLINE.compile.expect("the online back end compiles");
    // SAFETY: a NUL-terminated source, a real output, and a log of the size announced.
    let rc = unsafe { f(stage, text.as_ptr() as *const c_char, &mut sh, log.as_mut_ptr(), log.len()) };
    let msg: String = log.iter().take_while(|c| **c != 0).map(|c| *c as u8 as char).collect();
    assert_eq!(rc, 0, "compile failed: {msg}");
    (sh.usc_dw / 4, sh.temps.into())
}

/// `libmatrix/shader-source.cc`'s two precision macros.
const MACROS: &str =
    "#if defined(GL_ES) && defined(GL_FRAGMENT_PRECISION_HIGH)\n#define HIGHP_OR_DEFAULT highp\n#else\n\
#define HIGHP_OR_DEFAULT\n#endif\n#if defined(GL_ES)\n#define MEDIUMP_OR_DEFAULT mediump\n#else\n\
#define MEDIUMP_OR_DEFAULT\n#endif\n";
/// The default fragment precision `ShaderSource` adds.
const FPREC: &str = "#ifdef GL_ES\nprecision mediump float;\n#endif\n";

/// `ShaderSource::add_const` of a float (`%f`).
fn konst(name: &str, v: f64) -> String {
    format!("const float {name} = {v:.6};\n")
}

/// `blur-renderer.cpp`'s `$CONVOLUTION$` text for one pass, in `terrain-blur.frag`.
fn blur(file: &str, radius: i32, sigma: f64, horizontal: bool, step: f64, tilt: f64) -> String {
    let sigma = sigma.max(1.0);
    let s2 = 2.0 * sigma * sigma;
    let vals: Vec<f64> =
        (0..=radius).map(|i| 1.0 / (core::f64::consts::PI * s2).sqrt() * (-f64::from(i * i) / s2).exp()).collect();
    let sum: f64 = 2.0 * vals.iter().sum::<f64>() - vals[0];
    let mut c: String = vals.iter().enumerate().map(|(i, k)| konst(&format!("Kernel{i}"), k / sum)).collect();
    c += &konst("TiltShift", tilt);
    let ax = if horizontal { "X" } else { "Y" };
    c += &konst(&format!("TextureStep{ax}"), step);
    let mut ss = format!(
        "float step{ax} = TextureStep{ax} * abs(TiltShift - TextureCoord.y) / abs(1.0 - TiltShift);\nresult = \n"
    );
    for o in -radius..=radius {
        let v = if horizontal { format!("vec2({o}.0 * stepX, 0.0)") } else { format!("vec2(0.0, {o}.0 * stepY)") };
        ss += &format!("texture2D(Texture0, TextureCoord + {v}) * Kernel{} +\n", o.abs());
    }
    ss += "0.0 ;\n";
    format!("{MACROS}{FPREC}{c}{}", file.replace("$CONVOLUTION$", &ss))
}

/// (name, stage, ours: instructions and temps); etna_shc's in the comment.
/// terrain.frag was 75 before `dead_branch` (issue #29232): the two light
/// sums start at zero and get one light added, and the pass now reads each
/// start as the constant 0. Those two reads are all it changes; the back
/// end's own folds take the 4 instructions from there (71, one fewer than
/// etna's); `fold_constants` and `slot_constant_before` take it to 68.
/// quad.vert was 4 instructions and 3 temps before `alloc.rs` let a
/// temporary born by a copy of a dying input into some of its lanes take the
/// input's register: the position stays in t0 where `position` came in, as
/// etnaviv's does, and the `mov` of its xyz onto itself is dropped.
/// normalmap.frag was 5 temps and terrain.vert 9 before `alloc.rs` let a
/// temporary born by a write of only some of its lanes take a register read
/// for the last time by that write (`born_partial`, item gc-temps-fix-2):
/// normalmap's `vec3(val - valU, val - valV, height)` is built lane by lane
/// in the register of the `valU` fetch, which dies at its first lane.
/// terrain.vert was 40 before `alloc.rs` `shares_input` (item gc-vert-fix):
/// `vUv = uv` was a `mov` of `uv`'s register into a fresh one because `uv` is
/// fetched twice after it; the output now stays in `uv`'s register.
const GLMARK2: [(&str, u32, u32, u32); 10] = [
    ("terrain.vert", SHC_STAGE_VERTEX, 39, 8),     // etna 39, 9
    ("terrain.frag", SHC_STAGE_FRAGMENT, 68, 11),  // etna 72, 11
    ("tilt_h.frag", SHC_STAGE_FRAGMENT, 29, 5),    // etna 46, 5
    ("tilt_v.frag", SHC_STAGE_FRAGMENT, 29, 5),    // etna 46, 5
    ("bloom_h.frag", SHC_STAGE_FRAGMENT, 16, 5),   // etna 24, 5
    ("bloom_v.frag", SHC_STAGE_FRAGMENT, 16, 5),   // etna 24, 5
    ("normalmap.frag", SHC_STAGE_FRAGMENT, 17, 4), // etna 21, 4
    ("overlay.frag", SHC_STAGE_FRAGMENT, 2, 2),    // etna 2, 2
    ("quad.vert", SHC_STAGE_VERTEX, 3, 2),         // etna 4, 2
    ("luminance.frag", SHC_STAGE_FRAGMENT, 3, 3),  // etna 3, 3
];

/// The noise height map, `terrain-noise.frag` (4 calls of `snoise`; glmark2's
/// hash `terrain-1637be2eef2e8a5e`), as `ShaderSource` hands it over: instructions
/// and temporaries. etna_shc 414, 12. It was 455 before `dead_branch`
/// (issue #29232): two slots are now read as the constants stored in them,
/// the sum `surface3` starts at zero and the constant vector `snoise` reads.
/// 444 before `fold_step_complements`: each call's `l = 1.0 - g` was one
/// `add` more than reading `g`'s compare. 440 before
/// `literals_in_one_register`: taylorInvSqrt's `1.79 - 0.85 * r` was a `mul`
/// and an `add` in each call, its two literals in two constant registers.
/// 13 temps before `alloc.rs` `born_partial`, as normalmap's 5 and
/// terrain.vert's 9. 436 before `join_constant_lanes`: `permute`'s
/// `vec4(0.0, i1.c, i2.c, 1.0)` wrote its 0.0 and 1.0 lanes with two `mov`s
/// of immediates in each of its three uses per call; etnaviv's one `mov
/// t.x__w, u.xxxy`. 424 before item gc-noise-fix-7: the first call's
/// `1.0 * abs(42.0 * dot(..))` left a `mov t, |p|` (A2, `fold_abs_into_products`)
/// and the last `mad` of `n` wrote `.x` and a `mov` spread it to `.xyz`, the
/// slot `n` being written before (O, `retarget_producers`); etnaviv has
/// neither.
const NOISE: (u32, u32) = (422, 12);
/// The ten texts from a glmark2 checkout, in [`GLMARK2`]'s order.
fn glmark2_texts(root: &Path) -> Vec<String> {
    let rd = |n: &str| {
        std::fs::read_to_string(root.join("data/shaders").join(n))
            .unwrap_or_else(|e| panic!("{n} in {}: {e}", root.display()))
    };
    let b = rd("terrain-blur.frag");
    vec![
        format!("{MACROS}{}", rd("terrain.vert")),
        format!("{MACROS}{FPREC}{}", rd("terrain.frag")),
        // scene-terrain.cpp:84-121: tilt-shift radius 4, sigma 2.7, tilt 0.5; bloom radius 2, sigma 4
        blur(&b, 4, 2.7, true, 1.0 / 800.0, 0.5),
        blur(&b, 4, 2.7, false, 1.0 / 600.0, 0.5),
        blur(&b, 2, 4.0, true, 1.0 / 800.0, 0.0),
        blur(&b, 2, 4.0, false, 1.0 / 256.0, 0.0),
        format!("{MACROS}{FPREC}{}", rd("terrain-normalmap.frag")),
        format!("{MACROS}{FPREC}{}", rd("terrain-overlay.frag")),
        format!("{MACROS}{}", rd("terrain-texture.vert")),
        format!("{MACROS}{FPREC}{}", rd("terrain-luminance.frag")),
    ]
}

const HEAD: &str = "precision mediump float;\nvarying vec4 a;\nvarying vec4 b;\nuniform sampler2D T;\n";

/// The note's causes, one statement each (fragment stage), the counts ours. Not
/// compiled with `etna_shc`: the comment says what etnaviv emits for the same
/// statement in the note's glmark2 listings.
fn micro() -> Vec<(&'static str, u32, String, u32)> {
    let fs = |decl: &str, body: &str| format!("{HEAD}{decl}void main() {{ {body} }}\n");
    vec![
        // v1, terrain.vert's `vUv = uv`: a varying copied from an attribute read again after the
        // copy shares the attribute's register (`alloc.rs` `shares_input`, item gc-vert-fix), as
        // etnaviv keeps `vUv` where `uv` came in: 4 before it, a `mov` into a register of its own;
        // 3 before `join_constant_lanes` (item gc-noise-fix-6) read the position's 0.0 and 1.0 lanes
        // as one constant-file register in one `mov`
        (
            "v1",
            SHC_STAGE_VERTEX,
            "attribute vec2 uv;\nvarying vec2 v;\nvoid main() { v = uv; gl_Position = vec4(uv * 2.0, 0.0, 1.0); }\n"
                .to_string(),
            2,
        ),
        // t1, rank 1: a one-iteration loop over a uniform array; etnaviv unrolls it
        // and reads the constant file, as select.rs `unrolled` does
        (
            "t1",
            SHC_STAGE_FRAGMENT,
            fs("uniform vec4 P[1];\n", "vec4 c = a; for (int i = 0; i < 1; i++) { c += P[i]; } gl_FragColor = c;"),
            1,
        ),
        // t3, rank 3: one blur tap's `* Kernel +`; texld, mad as etnaviv
        ("t3", SHC_STAGE_FRAGMENT, fs("", "gl_FragColor = texture2D(T, a.xy) * 0.25 + b;"), 2),
        // t4, rank 4: tilt-shift's constant divisor; etnaviv folds it (add, mul), as select.rs
        // `fold_constants` does
        (
            "t4",
            SHC_STAGE_FRAGMENT,
            fs("const float S = 0.5;\n", "gl_FragColor = vec4(abs(S - a.y) / abs(1.0 - S));"),
            2,
        ),
        // t5, rank 5: two taps' offsets from one scalar; etnaviv one vec2 mul for both; rank T retargets
        // the first sum's store into the vec4 past the second tap, cc-copies drops the output copy;
        // the second vec2 is built in b's own register where b.x dies (`alloc.rs`
        // `partial_input_copy`, item gc-quadvert-temp), its copy of b.x dropped: 6 before it
        (
            "t5",
            SHC_STAGE_FRAGMENT,
            fs("", "gl_FragColor = vec4(a.xy + vec2(-1.0 * b.x, 0.0), a.xy + vec2(1.0 * b.x, 0.0));"),
            5,
        ),
        // t5v, rank T: t5 with the lanes of each vec2 swapped, tilt_v's shape; the product is stored
        // after the constant lane (rank T, `docs/notes/gc-compiler-ranks-3-5.md`)
        (
            "t5v",
            SHC_STAGE_FRAGMENT,
            fs("", "gl_FragColor = vec4(a.xy + vec2(0.0, -1.0 * b.x), a.xy + vec2(0.0, 1.0 * b.x));"),
            6,
        ),
        // t5a, rank 5': t5 with the scale `abs(b.x)`, provably >= +0 as tilt's
        // `TextureStep * abs(..)` is: each tap is one `mad` (`s.xxxx * (∓1, 0) +
        // a.xy`), and the two taps' `mad`s, writing .xy and .zw of one vec4 from
        // the same registers, are one (`peephole.rs` `merge_scalar_lanes`, item
        // gc-lum-fix). t5 and t5v cannot: the sign of `b.x` is not known, and a
        // zero lane `s * 0.0 + a.y` is `a.y + 0.0` only for s >= +0
        (
            "t5a",
            SHC_STAGE_FRAGMENT,
            fs("", "float s = abs(b.x); gl_FragColor = vec4(a.xy + vec2(-1.0 * s, 0.0), a.xy + vec2(1.0 * s, 0.0));"),
            1,
        ),
        // t7, noise rank N2: `snoise`'s `l = 1.0 - g` of `g = step(x0.yzx, x0.xyz)` is the
        // step's compare itself (`peephole.rs` `fold_step_complements`), as etnaviv reads its
        // `set.lt`: one `add` fewer (5 before it)
        (
            "t7",
            SHC_STAGE_FRAGMENT,
            fs(
                "",
                "vec3 g = step(a.yzx, a.xyz); vec3 l = 1.0 - g; gl_FragColor = vec4(min(g, l.zxy), max(g, l.zxy).x);",
            ),
            4,
        ),
        // t8, noise rank N3: taylorInvSqrt's `1.79 - 0.85 * r` with 0.85 placed in the last free
        // lane of a register and 1.79 in the next, as in the noise shader; the `mad` reads both from
        // the second (`select.rs` `literals_in_one_register`), as etnaviv's one `mad`: 3 before it
        (
            "t8",
            SHC_STAGE_FRAGMENT,
            fs("", "gl_FragColor = vec4(a.x * 0.11, a.y * 0.13, a.z * 0.17, 1.79 - 0.85 * b.x);"),
            2,
        ),
        // a2, noise rank A2: surface3's first `n += 1.0 * abs(42.0 * dot(..))`; the `abs` of the
        // product by the positive 42.0 moves onto its other factor and the copy of the product
        // becomes plain, read through (`peephole.rs` `fold_abs_into_products`, item
        // gc-noise-fix-7): 4 before it
        (
            "a2",
            SHC_STAGE_FRAGMENT,
            fs("", "float n = 0.0; n += 1.0 * abs(42.0 * dot(a, b)); gl_FragColor = vec4(n, a.yzw);"),
            3,
        ),
        // o, noise rank O: surface3's sum written twice, then spread to `.xyz` of the output; in a
        // program without branches the last `mad` writes the output's `.xyz` itself, as etnaviv's
        // `mad t1.xyz_` (`peephole.rs` `retarget_producers`, item gc-noise-fix-7): 4 before it
        (
            "o",
            SHC_STAGE_FRAGMENT,
            fs("", "float n = 0.0; n += 1.0 * abs(a.x); n += 0.5 * abs(b.x); gl_FragColor = vec4(vec3(n, n, n), 1.0);"),
            3,
        ),
    ]
}

#[test]
fn terrain_shaders_count() {
    let mut wrong = Vec::new();
    for (name, stage, src, want) in micro() {
        let (n, t) = count(stage, &src);
        println!("gc7000 micro {name}: {n} instructions, {t} temps (pinned {want})");
        if n != want {
            wrong.push(format!("{name}: {n} instructions, pinned {want}"));
        }
    }

    assert!(wrong.is_empty(), "counts moved; write the printed count into the shader's line:\n{}", wrong.join("\n"));
}

#[test]
#[ignore = "needs the glmark2 corpus: set GLMARK2_SRC to a glmark2 checkout, then --include-ignored"]
fn glmark2_terrain_shaders_count() {
    let mut wrong = Vec::new();
    let root = std::env::var_os("GLMARK2_SRC").expect("GLMARK2_SRC (a glmark2 checkout) is not set");
    let mut total = 0;
    for ((name, stage, want_n, want_t), src) in GLMARK2.iter().zip(glmark2_texts(Path::new(&root))) {
        let (n, t) = count(*stage, &src);
        println!("gc7000 {name}: {n} instructions, {t} temps (pinned {want_n}, {want_t})");
        if (n, t) != (*want_n, *want_t) {
            wrong.push(format!("{name}: {n} instructions {t} temps, pinned {want_n} {want_t}"));
        }
        total += n;
    }
    let nz = std::fs::read_to_string(Path::new(&root).join("data/shaders/terrain-noise.frag"))
        .unwrap_or_else(|e| panic!("terrain-noise.frag in {}: {e}", Path::new(&root).display()));
    let (nn, nt) = count(SHC_STAGE_FRAGMENT, &format!("{MACROS}{FPREC}{nz}"));
    println!(
        "gc7000 terrain-noise.frag: {nn} instructions, {nt} temps (pinned {}, {}; etna_shc 414)",
        NOISE.0, NOISE.1
    );
    if (nn, nt) != NOISE {
        wrong.push(format!("terrain-noise.frag: {nn} instructions {nt} temps, pinned {} {}", NOISE.0, NOISE.1));
    }
    println!("gc7000 terrain: {} instructions in the eleven (the ten {total} + noise {nn})", total + nn);
    println!("gc7000 terrain: {total} instructions in the ten (etna_shc 279)");
    assert!(wrong.is_empty(), "counts moved; write the printed count into the shader's line:\n{}", wrong.join("\n"));
}
